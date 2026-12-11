use super::*;

/// Drop performance symbols declared by one program, with the type each one drops.
pub(super) fn collect_drop_symbols(
    program: &Program,
    namespace: &str,
) -> Vec<(TypeName, SymbolIdentity)> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Perform(perform) if perform.is_drop_contract() => {
                let symbol_target = perform.target.stable_symbol_name();
                let symbol_namespace =
                    perform.module_import_namespace.as_deref().unwrap_or(namespace);
                let symbol = SymbolIdentity::specialized(
                    symbol_namespace,
                    SymbolKind::Performance,
                    "drop",
                    &["Drop", &symbol_target],
                )
                .ok()?;
                Some((perform.target.clone(), symbol))
            }
            _ => None,
        })
        .collect()
}
