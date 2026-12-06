use crate::ast::TypeName;

/// The canonical spelling of `type_name` with its role and arguments, used in
/// specialization keys and symbol names. A type that two modules declare is
/// named by its identity, not by the alias its importer gave its package.
///
/// REQ-CG-0020
pub(crate) fn canonical_type_name(type_name: &TypeName) -> String {
    let role = type_name
        .reference_role
        .as_ref()
        .map(|role| match role {
            crate::ast::Role::Abs => "abs ",
            crate::ast::Role::Ins => "ins ",
            crate::ast::Role::Erg => "erg ",
            crate::ast::Role::Dat => "dat ",
        })
        .unwrap_or("");
    let name = type_name.shared_symbol_name().unwrap_or_else(|| type_name.name.clone());
    if type_name.arguments.is_empty() {
        return format!("{role}{name}");
    }
    format!(
        "{role}{name}[{}]",
        type_name.arguments.iter().map(canonical_type_name).collect::<Vec<_>>().join(",")
    )
}
