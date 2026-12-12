//! The units that a program needs, and the declarations of them that its imports bring.

use std::collections::{BTreeSet, HashMap};

use crate::ast::{Program, TopLevelDecl};

use super::super::super::resolver::ModuleResolver;
use super::super::declarations::{
    append_internal_declarations, append_public_declarations, append_types, qualify_import_path,
};
use super::super::types::ModuleError;
use super::super::unit::ModuleUnit;
use super::super::visibility::validate_import_visibility;

#[allow(clippy::too_many_arguments)]
pub(super) fn collect_root_imports(
    program: &Program,
    importer_module_path: Option<&str>,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    imported_paths: &mut BTreeSet<String>,
    units: &mut Vec<ModuleUnit>,
    local_declarations: &mut Vec<TopLevelDecl>,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut BTreeSet<(String, String, String, Option<String>)>,
    friend_modules: &BTreeSet<String>,
) -> Result<(), ModuleError> {
    for declaration in &program.declarations {
        let TopLevelDecl::Import(import) = declaration else {
            local_declarations.push(declaration.clone());
            caller_declarations.push(declaration.clone());
            continue;
        };
        caller_declarations.push(declaration.clone());
        let namespace = import_namespace(import);
        let import_path = importer_module_path
            .map(|module_path| qualify_import_path(module_path, &import.path))
            .unwrap_or_else(|| import.path.clone());
        collect_unit(
            &import_path,
            program,
            resolver,
            overlays,
            imported_paths,
            units,
            caller_declarations,
            appended_symbols,
            namespace.as_deref(),
            import.is_open,
            &import.selected,
            friend_modules,
        )?;
    }
    Ok(())
}

fn import_namespace(import: &crate::ast::ImportDecl) -> Option<String> {
    Some(
        import
            .alias
            .clone()
            .or_else(|| import.path.rsplit("::").next().map(str::to_owned))
            .unwrap_or_else(|| import.path.clone()),
    )
}

/// A module that the program imports: the declarations that the import brings are known under the
/// name it binds.
#[allow(clippy::too_many_arguments)]
fn collect_unit(
    module_path: &str,
    importer: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    imported_paths: &mut BTreeSet<String>,
    units: &mut Vec<ModuleUnit>,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut BTreeSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
    friend_modules: &BTreeSet<String>,
) -> Result<(), ModuleError> {
    let unit = load_unit(
        module_path,
        importer,
        resolver,
        overlays,
        imported_paths,
        units,
        caller_declarations,
        appended_symbols,
        namespace,
        friend_modules,
    )?;
    append_unit_declarations(
        &unit,
        module_path,
        caller_declarations,
        appended_symbols,
        namespace,
        is_friend(module_path, friend_modules),
        open_import,
        selected,
    );
    Ok(())
}

pub(super) fn is_friend(module_path: &str, friend_modules: &BTreeSet<String>) -> bool {
    friend_modules
        .iter()
        .any(|friend| module_path == friend || module_path.starts_with(&format!("{friend}::")))
}

/// The unit of a module that `importer` imports, and once for each module the units that it needs
/// itself. Of a module that another module imports, the program knows the types and the roles: a
/// signature can name them. Its verbs and its constants are known under a name that only the
/// module that imports it binds, which is not a name of the program.
///
/// REQ-MOD-0026
#[allow(clippy::too_many_arguments)]
fn load_unit(
    module_path: &str,
    importer: &Program,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    imported_paths: &mut BTreeSet<String>,
    units: &mut Vec<ModuleUnit>,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut BTreeSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    friend_modules: &BTreeSet<String>,
) -> Result<ModuleUnit, ModuleError> {
    let unit = super::super::unit::load_module_unit_with_overlays(resolver, module_path, overlays)?;
    let friend = is_friend(module_path, friend_modules);
    if !friend {
        validate_import_visibility(importer, module_path, namespace, &unit, resolver, overlays)?;
    }
    if imported_paths.insert(module_path.to_owned()) {
        collect_imported_units(
            module_path,
            &unit,
            resolver,
            overlays,
            imported_paths,
            units,
            caller_declarations,
            appended_symbols,
            friend_modules,
        )?;
        append_types(caller_declarations, &unit, module_path, friend, appended_symbols);
        units.push(unit.clone());
    }
    Ok(unit)
}

#[allow(clippy::too_many_arguments)]
fn append_unit_declarations(
    unit: &ModuleUnit,
    module_path: &str,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut BTreeSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    friend: bool,
    open_import: bool,
    selected: &[String],
) {
    if friend {
        append_friend_unit_declarations(
            unit,
            module_path,
            caller_declarations,
            appended_symbols,
            namespace,
            open_import,
            selected,
        );
    } else {
        append_public_unit_declarations(
            unit,
            module_path,
            caller_declarations,
            appended_symbols,
            namespace,
            open_import,
            selected,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn append_friend_unit_declarations(
    unit: &ModuleUnit,
    module_path: &str,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut BTreeSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
) {
    if selected.is_empty() {
        append_internal_declarations(
            caller_declarations,
            unit,
            module_path,
            namespace,
            appended_symbols,
        );
    }
    if !open_import && selected.is_empty() {
        return;
    }
    if selected.is_empty() {
        append_internal_declarations(
            caller_declarations,
            unit,
            module_path,
            None,
            appended_symbols,
        );
        return;
    }
    append_public_unit_declarations(
        unit,
        module_path,
        caller_declarations,
        appended_symbols,
        namespace,
        true,
        selected,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_public_unit_declarations(
    unit: &ModuleUnit,
    module_path: &str,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut BTreeSet<(String, String, String, Option<String>)>,
    namespace: Option<&str>,
    open_import: bool,
    selected: &[String],
) {
    append_public_declarations(
        caller_declarations,
        unit,
        module_path,
        namespace,
        selected,
        appended_symbols,
    );
    if open_import || !selected.is_empty() {
        append_public_declarations(
            caller_declarations,
            unit,
            module_path,
            None,
            selected,
            appended_symbols,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_imported_units(
    module_path: &str,
    unit: &ModuleUnit,
    resolver: &ModuleResolver,
    overlays: &HashMap<std::path::PathBuf, String>,
    imported_paths: &mut BTreeSet<String>,
    units: &mut Vec<ModuleUnit>,
    caller_declarations: &mut Vec<TopLevelDecl>,
    appended_symbols: &mut BTreeSet<(String, String, String, Option<String>)>,
    friend_modules: &BTreeSet<String>,
) -> Result<(), ModuleError> {
    for declaration in &unit.implementation().declarations {
        let TopLevelDecl::Import(import) = declaration else { continue };
        let import_path = qualify_import_path(module_path, &import.path);
        if import_path == module_path {
            // A binding of the unit's own modules (ADR-0110): already loaded.
            continue;
        }
        load_unit(
            &import_path,
            unit.implementation(),
            resolver,
            overlays,
            imported_paths,
            units,
            caller_declarations,
            appended_symbols,
            import_namespace(import).as_deref(),
            friend_modules,
        )?;
    }
    Ok(())
}
