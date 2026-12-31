use crate::ast::{Expr, StructField};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::types::canonical_type_name;

pub(in crate::semantic) fn root_binding(expression: &Expr) -> Option<(&str, SourceSpan)> {
    match expression {
        Expr::Identifier { name, span, .. } => Some((name, *span)),
        Expr::FieldAccess { object, .. } => root_binding(object),
        Expr::Index { target, .. } => root_binding(target),
        _ => None,
    }
}

impl Analyzer {
    /// REQ-VIEW-0010: a field access follows the access state of the containing expression.
    pub(crate) fn validate_field_access(
        &self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(holder) = self.place_struct_type(object).or_else(|| self.place_pack_type(object))
        else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: "<non-struct>".to_owned(),
                    field: field.to_owned(),
                },
                span,
            });
        };
        let is_pack_storage = field == "storage" && self.place_pack_type(object).is_some();
        if self.struct_field(&holder.name, field).is_none()
            && self.pack_field(&holder.name, field).is_none()
            && !is_pack_storage
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: canonical_type_name(&holder),
                    field: field.to_owned(),
                },
                span,
            });
        }
        Ok(())
    }

    /// The field `field` of the struct that is declared as `struct_name`.
    pub(crate) fn struct_field(&self, struct_name: &str, field: &str) -> Option<&StructField> {
        self.struct_types.get(struct_name).and_then(|definition| {
            definition.fields.iter().find(|candidate| candidate.name == field)
        })
    }
}
