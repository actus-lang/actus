use crate::ast::{StructField, StructFieldRole};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// Validates the ownership role of one struct field declaration. An `ins` field
    /// is rejected with `E1094`, and an `abs` field of the type of a value with `E1147`: a scalar and
    /// a `String` have no view, and a `Buffer` and aggregates have (ADR-0046 2.3).
    /// REQ-VIEW-0015, REQ-VIEW-0128: the `abs` field of a value is rejected. REQ-VIEW-0028: an `ins` field is
    /// rejected.
    pub(super) fn validate_field_role(
        &self,
        struct_name: &str,
        field: &StructField,
    ) -> Result<(), SemanticError> {
        if field.role == StructFieldRole::Abs && self.type_is_value(&field.ty) {
            return Err(SemanticError {
                kind: SemanticErrorKind::ScalarViewField {
                    struct_name: struct_name.to_owned(),
                    field: field.name.clone(),
                    type_name: field.ty.name.clone(),
                },
                span: SourceSpan::new(field.span.start, field.span.end),
            });
        }
        if field.role != StructFieldRole::Ins {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidStructFieldRole {
                struct_name: struct_name.to_owned(),
                field: field.name.clone(),
                role: "ins".to_owned(),
            },
            span: SourceSpan::new(field.span.start, field.span.end),
        })
    }
}
