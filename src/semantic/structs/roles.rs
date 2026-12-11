use crate::ast::{StructField, StructFieldRole};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// Validates the ownership role of one struct field declaration. An `ins` field
    /// is rejected with `E1094`, and an `abs` field of a scalar type with `E1147`: a scalar has no
    /// view, and `String`, `Buffer` and aggregates have (ADR-0046 2.3).
    /// REQ-VIEW-0015: the `abs` field of a scalar type is rejected. REQ-VIEW-0028: an `ins` field is
    /// rejected.
    pub(super) fn validate_field_role(
        &self,
        struct_name: &str,
        field: &StructField,
    ) -> Result<(), SemanticError> {
        if field.role == StructFieldRole::Abs && self.type_is_scalar(&field.ty) {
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

pub(super) fn ensure_field_mutable(
    struct_name: &str,
    field: &StructField,
    span: SourceSpan,
) -> Result<(), SemanticError> {
    if field.role != StructFieldRole::Abs {
        return Ok(());
    }
    Err(SemanticError {
        kind: SemanticErrorKind::FrozenStructField {
            struct_name: struct_name.to_owned(),
            field: field.name.clone(),
        },
        span,
    })
}
