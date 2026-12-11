use crate::semantic::{ScalarViewTypeError, SemanticErrorKind};

/// The messages of `E1147`: a scalar is a value, and nothing views it (REQ-VIEW-0016).
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::ScalarViewField { struct_name, field, type_name } => {
            format!(
                "field `{field}` of `{struct_name}` is an `abs` view of the scalar type `{type_name}`; a scalar is copied, so declare a plain field"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Argument { type_name }) => {
            format!(
                "`abs {type_name}` is not a view: a scalar is a value (ADR-0126); write `{type_name}`"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Instantiation {
            declaration,
            parameter,
            type_name,
        }) => {
            format!(
                "`{declaration}` holds `abs {parameter}`, but `{parameter}` is the scalar `{type_name}`; a scalar is a value, not a view (ADR-0126)"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::DynamicObject { type_name }) => {
            format!(
                "no dynamic object stands for the scalar `{type_name}`: a scalar is a value, not a participant (ADR-0126)"
            )
        }
        _ => return None,
    };
    Some(message)
}
