use crate::semantic::{ScalarViewTypeError, SemanticErrorKind};

/// How a message speaks of a value of the type `type_name`: what it calls such a value, what it
/// calls the type, and the record that says why it is a value.
fn words(type_name: &str) -> (&'static str, String, &'static str) {
    match type_name {
        "String" => ("a `String`", "`String`".to_owned(), "ADR-0156"),
        _ => ("a scalar", format!("the scalar `{type_name}`"), "ADR-0126"),
    }
}

/// The messages of `E1147`: a scalar and a `String` are values, and nothing views a value.
/// REQ-VIEW-0016, REQ-VIEW-0128
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::ScalarViewField { struct_name, field, type_name } => {
            let (value, ..) = words(type_name);
            let scalar = if type_name == "String" { "" } else { "scalar " };
            format!(
                "field `{field}` of `{struct_name}` is an `abs` view of the {scalar}type `{type_name}`; {value} is copied, so declare a plain field"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Argument { type_name }) => {
            let (value, _, record) = words(type_name);
            format!(
                "`abs {type_name}` is not a view: {value} is a value ({record}); write `{type_name}`"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Instantiation {
            declaration,
            parameter,
            type_name,
        }) => {
            let (value, named, record) = words(type_name);
            format!(
                "`{declaration}` holds `abs {parameter}`, but `{parameter}` is {named}; {value} is a value, not a view ({record})"
            )
        }
        SemanticErrorKind::ScalarViewType(ScalarViewTypeError::DynamicObject { type_name }) => {
            let (value, named, record) = words(type_name);
            format!(
                "no dynamic object stands for {named}: {value} is a value, not a participant ({record})"
            )
        }
        _ => return None,
    };
    Some(message)
}
