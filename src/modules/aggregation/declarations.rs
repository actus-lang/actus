use std::collections::HashSet;

use crate::ast::{ExternalVerbDecl, ForeignAbi, TopLevelDecl};

use super::collision::external_contract;
use super::registry::{declaration_name, declared_identity, provider_declaration_id};
use super::unit::ModuleUnit;
use super::validation::{
    declarations_are_identical_without_spans, export_identity, target_scopes_are_disjoint,
    target_selector,
};

pub(super) fn append_internal_declarations(
    target: &mut Vec<TopLevelDecl>,
    unit: &ModuleUnit,
    module_path: &str,
    namespace: Option<&str>,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
) {
    for declaration in &unit.implementation().declarations {
        if matches!(declaration, TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_)) {
            continue;
        }
        let Some((kind, name)) = export_identity(declaration) else { continue };
        let provider = provider_of_type(declaration, unit);
        if kind != "verb"
            && target.iter().any(|existing| holds_declaration(existing, declaration, provider))
        {
            continue;
        }
        let key = (
            module_path.to_owned(),
            format!("internal:{kind}:{name}"),
            namespace.unwrap_or_default().to_owned(),
            target_selector(declaration).map(str::to_owned),
        );
        if appended_symbols.insert(key) {
            target.push(caller_declaration(declaration, namespace, unit));
        }
    }
}

pub(in crate::modules::aggregation) fn qualify_import_path(
    importer: &str,
    imported: &str,
) -> String {
    if importer.starts_with("std::") && !imported.contains("::") {
        format!("std::{imported}")
    } else {
        imported.to_owned()
    }
}

/// The namespace imports of `unit`, which its exported declarations still use.
fn append_unit_imports(
    target: &mut Vec<TopLevelDecl>,
    unit: &ModuleUnit,
    module_path: &str,
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
) {
    for declaration in &unit.implementation().declarations {
        let TopLevelDecl::Import(import) = declaration else { continue };
        if import.is_open {
            continue;
        }
        let binding = import
            .alias
            .clone()
            .or_else(|| import.path.rsplit("::").next().map(str::to_owned))
            .unwrap_or_else(|| import.path.clone());
        let key = (module_path.to_owned(), format!("import:{binding}"), String::new(), None);
        if appended_symbols.insert(key) {
            let mut imported = import.clone();
            imported.path = qualify_import_path(module_path, &import.path);
            target.push(TopLevelDecl::Import(imported));
        }
    }
}

pub(super) fn append_public_declarations(
    target: &mut Vec<TopLevelDecl>,
    unit: &ModuleUnit,
    module_path: &str,
    namespace: Option<&str>,
    selected: &[String],
    appended_symbols: &mut HashSet<(String, String, String, Option<String>)>,
) {
    append_unit_imports(target, unit, module_path, appended_symbols);
    for declaration in &unit.implementation().declarations {
        let Some((kind, name)) = export_identity(declaration) else { continue };
        if !reaches_importer(declaration, kind, &name, unit, selected) {
            continue;
        }
        let symbol_namespace =
            matches!(kind, "verb" | "const").then(|| namespace.unwrap_or_default().to_owned());
        let key = (
            module_path.to_owned(),
            format!("{kind}:{name}"),
            symbol_namespace.unwrap_or_default(),
            target_selector(declaration).map(str::to_owned),
        );
        if !appended_symbols.insert(key) {
            continue;
        }
        let imported = caller_declaration(declaration, namespace, unit);
        if !has_compatible_external_declaration(target, &imported)
            && !is_taken_bare_constant(target, &imported)
            && !has_identical_imported_declaration(target, &imported)
        {
            target.push(imported);
        }
    }
}

/// Whether the importer receives `declaration`: an exported declaration it
/// selected, or the drop contract of an exported type it selected. A drop
/// contract is the last action of every owner of its type, so it reaches every
/// importer that can hold an owner, whether or not its `perform` is `open`
/// (REQ-CLEAN-0087).
fn reaches_importer(
    declaration: &TopLevelDecl,
    kind: &str,
    name: &str,
    unit: &ModuleUnit,
    selected: &[String],
) -> bool {
    let is_selected = |name: &str| selected.is_empty() || selected.iter().any(|item| item == name);
    match declaration {
        TopLevelDecl::Perform(perform) if perform.is_drop_contract() => {
            let target = perform.target.name.as_str();
            ["struct", "enum", "pack"].iter().any(|kind| unit.exports().contains(kind, target))
                && is_selected(target)
        }
        _ => unit.exports().contains(kind, name) && is_selected(name),
    }
}

/// REQ-MOD-0008, REQ-MOD-0010, REQ-MOD-0011: a verb, a constant, a struct, an enum or a pack of
/// another module is never merged with an identical one.
fn has_identical_imported_declaration(
    declarations: &[TopLevelDecl],
    candidate: &TopLevelDecl,
) -> bool {
    let Some(candidate_identity) = export_identity(candidate) else { return false };
    // Two verbs, constants, structs, enums or packs of two modules are never merged, whatever
    // their text; only a native declaration (`has_compatible_external_declaration`) or a role
    // is shared.
    if matches!(candidate_identity.0, "verb" | "const" | "struct" | "enum" | "pack" | "role") {
        return false;
    }
    declarations.iter().any(|declaration| {
        export_identity(declaration).as_ref() == Some(&candidate_identity)
            && declarations_are_identical_without_spans(declaration, candidate)
    })
}

fn has_compatible_external_declaration(
    declarations: &[TopLevelDecl],
    candidate: &TopLevelDecl,
) -> bool {
    let Some((candidate_kind, candidate_name)) = export_identity(candidate) else { return false };
    let Some(candidate_contract) = external_contract(candidate) else { return false };
    declarations.iter().any(|declaration| {
        let Some((kind, name)) = export_identity(declaration) else { return false };
        kind == candidate_kind
            && name == candidate_name
            && !target_scopes_are_disjoint(target_selector(declaration), target_selector(candidate))
            && external_contract(declaration).as_ref() == Some(&candidate_contract)
    })
}

/// REQ-MOD-0010: a constant that is opened keeps its bare name, and a bare name
/// that the program or another opened module already holds is not taken again:
/// an unqualified use of it is `E1155`, and each module's constant stays
/// reachable under its own qualifier.
fn is_taken_bare_constant(target: &[TopLevelDecl], candidate: &TopLevelDecl) -> bool {
    let TopLevelDecl::Constant(constant) = candidate else { return false };
    !constant.name.contains("::")
        && target.iter().any(|existing| {
            matches!(existing, TopLevelDecl::Constant(held) if held.name == constant.name)
        })
}

/// REQ-MOD-0010: an imported constant is a declaration of its provider. Under a
/// namespace it is `binding::NAME`, and its initializer names the constants of
/// its own module the same way, so two modules' constants of one name stay two
/// constants whatever else the program declares.
pub(super) fn imported_constant(
    constant: &crate::ast::ConstantDecl,
    namespace: Option<&str>,
    module_declarations: &[TopLevelDecl],
) -> crate::ast::ConstantDecl {
    let mut imported = constant.clone();
    let Some(namespace) = namespace else { return imported };
    let siblings = module_declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Constant(sibling) => Some(sibling.name.as_str()),
            _ => None,
        })
        .collect::<HashSet<_>>();
    qualify_constant_names(&mut imported.initializer, namespace, &siblings);
    imported.name = format!("{namespace}::{}", constant.name);
    imported
}

/// A constant value is built from literals, names, groupings, negations, casts
/// and binary operators only.
fn qualify_constant_names(
    expression: &mut crate::ast::Expr,
    namespace: &str,
    siblings: &HashSet<&str>,
) {
    use crate::ast::Expr;
    match expression {
        Expr::Identifier { name, .. } if siblings.contains(name.as_str()) => {
            *name = format!("{namespace}::{name}");
        }
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. } => qualify_constant_names(expression, namespace, siblings),
        Expr::Binary { left, right, .. } => {
            qualify_constant_names(left, namespace, siblings);
            qualify_constant_names(right, namespace, siblings);
        }
        _ => {}
    }
}

/// REQ-TYPE-0025: the declaration as the caller sees it. A struct, enum, pack
/// or role keeps the identity of the module that declares it, whatever
/// binding or facade reached it.
fn caller_declaration(
    declaration: &TopLevelDecl,
    namespace: Option<&str>,
    unit: &ModuleUnit,
) -> TopLevelDecl {
    let module_symbol_namespace = Some(unit.identity().namespace().symbol_prefix());
    let module_declarations = &unit.implementation().declarations;
    match declaration {
        TopLevelDecl::Struct(_)
        | TopLevelDecl::Enum(_)
        | TopLevelDecl::Pack(_)
        | TopLevelDecl::Role(_) => provider_identity(declaration.clone(), unit),
        TopLevelDecl::Constant(constant) => {
            TopLevelDecl::Constant(imported_constant(constant, namespace, module_declarations))
        }
        TopLevelDecl::Perform(perform) => {
            let mut imported = perform.clone();
            imported.module_import = true;
            imported.module_import_namespace = module_symbol_namespace.map(str::to_owned);
            imported.provider_module = Some(unit.identity().module_path().to_owned());
            TopLevelDecl::Perform(imported)
        }
        TopLevelDecl::Verb(verb) => TopLevelDecl::ExternalVerb(ExternalVerbDecl {
            is_open: verb.is_open,
            doc: verb.doc.clone(),
            contract: verb.contract.clone(),
            unsafe_boundary: false,
            module_import: true,
            abi: ForeignAbi::C,
            metadata: verb.metadata.clone(),
            name: qualified_name(namespace, &verb.name),
            native_symbol: namespace.map(|_| verb.name.clone()),
            provider_namespace: module_symbol_namespace.map(str::to_owned),
            generic_parameters: verb.generic_parameters.clone(),
            params: verb.params.clone(),
            return_type: verb.return_type.clone(),
            span: verb.span,
            identity: verb.identity.or_else(|| Some(provider_of(unit, &verb.name))),
        }),
        TopLevelDecl::ExternalVerb(verb) => {
            let mut imported = verb.clone();
            imported.unsafe_boundary = false;
            imported.module_import = true;
            imported.identity = verb.identity.or_else(|| Some(provider_of(unit, &verb.name)));
            if let Some(namespace) = namespace {
                imported.native_symbol =
                    Some(imported.native_symbol.clone().unwrap_or_else(|| imported.name.clone()));
                imported.name = qualified_name(Some(namespace), &imported.name);
            }
            TopLevelDecl::ExternalVerb(imported)
        }
        _ => declaration.clone(),
    }
}

fn qualified_name(namespace: Option<&str>, name: &str) -> String {
    namespace.map_or_else(|| name.to_owned(), |namespace| format!("{namespace}::{name}"))
}

/// REQ-MOD-0026: the identity of the declaration `name` of `unit`. An imported verb carries it,
/// so that its signature names types the way the module that declares it does.
fn provider_of(unit: &ModuleUnit, name: &str) -> crate::ast::DeclarationId {
    provider_declaration_id(
        unit.identity().package(),
        unit.identity().module_path(),
        unit.identity().dependency_key_segments(),
        name,
    )
}

fn provider_identity(mut declaration: TopLevelDecl, unit: &ModuleUnit) -> TopLevelDecl {
    let identity = Some(provider_of(unit, declaration_name(&declaration).unwrap_or_default()));
    match &mut declaration {
        TopLevelDecl::Struct(value) => value.identity = identity,
        TopLevelDecl::Enum(value) => value.identity = identity,
        TopLevelDecl::Pack(value) => value.identity = identity,
        TopLevelDecl::Role(value) => value.identity = identity,
        _ => {}
    }
    declaration
}

/// The identity of the struct, enum or pack that `unit` declares as `declaration`.
fn provider_of_type(
    declaration: &TopLevelDecl,
    unit: &ModuleUnit,
) -> Option<crate::ast::DeclarationId> {
    matches!(
        declaration,
        TopLevelDecl::Struct(_)
            | TopLevelDecl::Enum(_)
            | TopLevelDecl::Pack(_)
            | TopLevelDecl::Role(_)
    )
    .then(|| provider_of(unit, declaration_name(declaration).unwrap_or_default()))
}

/// REQ-MOD-0011: whether `existing` is the declaration `candidate` names: the same type (by its identity,
/// `provider` for a candidate of the unit) or, for any other declaration, the same kind and name.
fn holds_declaration(
    existing: &TopLevelDecl,
    candidate: &TopLevelDecl,
    provider: Option<crate::ast::DeclarationId>,
) -> bool {
    let (Some(held), Some(wanted)) = (export_identity(existing), export_identity(candidate)) else {
        return false;
    };
    if held != wanted {
        return false;
    }
    match provider {
        // A type of one name from another module is another type.
        Some(provider) => declared_identity(existing) == Some(provider),
        None => true,
    }
}
