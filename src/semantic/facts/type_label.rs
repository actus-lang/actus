use crate::ast::TypeName;

/// Spells a type the way every front end prints it: `Name` or
/// `Name[Argument, Argument]`.
pub(super) fn type_label(type_name: &TypeName) -> String {
    if type_name.arguments.is_empty() {
        return type_name.name.clone();
    }
    format!(
        "{}[{}]",
        type_name.name,
        type_name.arguments.iter().map(type_label).collect::<Vec<_>>().join(", ")
    )
}
