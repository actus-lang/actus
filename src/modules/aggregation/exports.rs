use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::ast::{Program, TopLevelDecl};

use super::super::resolver::ModuleResolver;
use super::types::{ExportedSymbol, ModuleError, ModuleExports};
use super::unit::ModuleUnit;
use super::validation::{
    export_identity, target_scopes_are_disjoint, target_selector, validate_open_siblings,
};
use crate::session::read_source_file;

pub fn exports_module(
    resolver: &ModuleResolver,
    module_path: &str,
) -> Result<ModuleExports, ModuleError> {
    exports_module_with_overlays(resolver, module_path, &HashMap::new())
}

pub fn exports_module_with_overlays(
    resolver: &ModuleResolver,
    module_path: &str,
    overlays: &HashMap<PathBuf, String>,
) -> Result<ModuleExports, ModuleError> {
    let resolved =
        resolver.resolve_for_aggregation(module_path).map_err(ModuleError::Resolution)?;
    let parsed = parse_sources(resolver, resolved.source_files(), overlays)?;
    validate_open_siblings(
        module_path,
        resolved.facade(),
        resolved.siblings(),
        resolved.children(),
        &parsed[0].1,
    )?;
    let mut exports = ModuleExports { symbols: Vec::new() };
    append_exports(&mut exports, collect_exports(&parsed), module_path, module_path)?;
    let opened_children = parsed[0]
        .1
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            // Unit-scoped openings are not exports of the unit (ADR-0111).
            TopLevelDecl::OpenSibling(open) if !open.unit => Some(open.name.as_str()),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    for child in resolved.children() {
        let child_name = child.module_path().rsplit("::").next().unwrap_or_default();
        if opened_children.contains(child_name) {
            let child_exports =
                exports_child_module_with_overlays(resolver, module_path, child_name, overlays)?;
            append_exports(&mut exports, child_exports, module_path, child.module_path())?;
        }
    }
    Ok(exports)
}

/// An exported symbol with the declaration it names, as parsed from the file
/// the module exports it from.
#[derive(Clone, Debug)]
pub struct ExportedDeclaration {
    pub symbol: ExportedSymbol,
    pub declaration: TopLevelDecl,
}

/// The declarations of `module_path` that other modules can import: the
/// exports of [`exports_module_with_overlays`], each with its declaration. The
/// export rules are the ones of that function; nothing is decided again here.
///
/// REQ-PKG-0047
pub fn exported_declarations(
    resolver: &ModuleResolver,
    module_path: &str,
    overlays: &HashMap<PathBuf, String>,
) -> Result<Vec<ExportedDeclaration>, ModuleError> {
    let exports = exports_module_with_overlays(resolver, module_path, overlays)?;
    let mut parsed: BTreeMap<PathBuf, Program> = BTreeMap::new();
    let mut declarations = Vec::new();
    for symbol in exports.symbols {
        if !parsed.contains_key(&symbol.source) {
            let program = parse_sources(resolver, [symbol.source.as_path()], overlays)?
                .into_iter()
                .next()
                .map(|(_, program)| program);
            parsed.extend(program.map(|program| (symbol.source.clone(), program)));
        }
        let found = parsed.get(&symbol.source).and_then(|program| {
            export_position(program, &symbol).map(|index| &program.declarations[index])
        });
        if let Some(declaration) = found {
            declarations.push(ExportedDeclaration { symbol, declaration: declaration.clone() });
        }
    }
    Ok(declarations)
}

/// The declarations `unit` exports, as the plan that holds the unit annotated
/// them: every type a signature names carries the identity it resolves to
/// (ADR-0108). The export rules are the ones of [`exported_declarations`]; the
/// declaration is found in the file as it was parsed and taken at the same
/// place from the annotated program of that file, because annotation may
/// respell the name of a type declaration but never adds, removes or moves a
/// declaration.
///
/// REQ-PKG-0047, REQ-PKG-0048
pub(crate) fn exported_annotated_declarations(
    resolver: &ModuleResolver,
    unit: &ModuleUnit,
) -> Result<Vec<ExportedDeclaration>, ModuleError> {
    let mut parsed: BTreeMap<PathBuf, Program> = BTreeMap::new();
    let mut declarations = Vec::new();
    for symbol in &unit.exports().symbols {
        if !parsed.contains_key(&symbol.source) {
            let (_, program) = parse_sources(resolver, [symbol.source.as_path()], &HashMap::new())?
                .into_iter()
                .next()
                .expect("one source file gives one program");
            parsed.insert(symbol.source.clone(), program);
        }
        let Some(index) = export_position(&parsed[&symbol.source], symbol) else { continue };
        let annotated = unit
            .sources()
            .iter()
            .find(|source| source.path() == symbol.source)
            .and_then(|source| source.program().declarations.get(index))
            .unwrap_or_else(|| {
                panic!(
                    "internal compiler error: the export `{}` of `{}` is not in its module unit",
                    symbol.name,
                    symbol.source.display()
                )
            });
        declarations
            .push(ExportedDeclaration { symbol: symbol.clone(), declaration: annotated.clone() });
    }
    Ok(declarations)
}

/// The place in `program` of the open declaration that `symbol` exports.
fn export_position(program: &Program, symbol: &ExportedSymbol) -> Option<usize> {
    program.declarations.iter().position(|declaration| {
        declaration_is_open(declaration)
            && export_identity(declaration)
                .is_some_and(|(kind, name)| kind == symbol.kind && name == symbol.name)
    })
}

fn exports_child_module_with_overlays(
    resolver: &ModuleResolver,
    parent_module_path: &str,
    child_name: &str,
    overlays: &HashMap<PathBuf, String>,
) -> Result<ModuleExports, ModuleError> {
    let child =
        resolver.resolve_child(parent_module_path, child_name).map_err(ModuleError::Resolution)?;
    let parsed = parse_sources(resolver, child.source_files(), overlays)?;
    validate_open_siblings(
        child.module_path(),
        child.facade(),
        child.siblings(),
        child.children(),
        &parsed[0].1,
    )?;
    let mut exports = ModuleExports { symbols: Vec::new() };
    append_exports(
        &mut exports,
        collect_exports(&parsed),
        child.module_path(),
        child.module_path(),
    )?;
    let opened_children = parsed[0]
        .1
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            // Unit-scoped openings are not exports of the unit (ADR-0111).
            TopLevelDecl::OpenSibling(open) if !open.unit => Some(open.name.as_str()),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    for nested in child.children() {
        let nested_name = nested.module_path().rsplit("::").next().unwrap_or_default();
        if opened_children.contains(nested_name) {
            let nested_exports = exports_child_module_with_overlays(
                resolver,
                child.module_path(),
                nested_name,
                overlays,
            )?;
            append_exports(
                &mut exports,
                nested_exports,
                child.module_path(),
                nested.module_path(),
            )?;
        }
    }
    Ok(exports)
}

fn parse_sources<'a, I>(
    resolver: &ModuleResolver,
    source_paths: I,
    overlays: &HashMap<PathBuf, String>,
) -> Result<Vec<(PathBuf, Program)>, ModuleError>
where
    I: IntoIterator<Item = &'a Path>,
{
    source_paths
        .into_iter()
        .map(|source_path| {
            let source = overlays.get(source_path).cloned().map(Ok).unwrap_or_else(|| {
                read_source_file(resolver.session(), source_path).map_err(|error| {
                    ModuleError::Read { path: source_path.to_owned(), message: error.to_string() }
                })
            })?;
            let program = crate::session::parse_source(resolver.session(), source_path, &source)
                .program()
                .map_err(|error| ModuleError::frontend(source_path, error))?;
            Ok((source_path.to_owned(), program))
        })
        .collect()
}

fn append_exports(
    target: &mut ModuleExports,
    incoming: ModuleExports,
    first_module: &str,
    second_module: &str,
) -> Result<(), ModuleError> {
    let mut incoming_names = BTreeSet::new();
    for symbol in incoming.symbols {
        let identity = (symbol.kind.clone(), symbol.name.clone());
        let incoming_identity = (identity.0.clone(), identity.1.clone(), symbol.target.clone());
        if target.symbols.iter().any(|existing| {
            (existing.kind.clone(), existing.name.clone()) == identity
                && !target_scopes_are_disjoint(existing.target.as_deref(), symbol.target.as_deref())
        }) || !incoming_names.insert(incoming_identity)
        {
            return Err(ModuleError::SymbolCollision {
                symbol: format!("{} `{}`", symbol.kind, symbol.name),
                first_module: first_module.to_owned(),
                second_module: second_module.to_owned(),
            });
        }
        target.symbols.push(symbol);
    }
    Ok(())
}

fn collect_exports(parsed: &[(PathBuf, Program)]) -> ModuleExports {
    let mut symbols = Vec::new();
    let mut visited = BTreeSet::new();
    let facade_opens = parsed[0]
        .1
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::OpenSibling(sibling) if !sibling.unit => Some(sibling.name.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    // A declaration marked `open` in the facade file itself is exported, and a
    // single-file module is its own facade.
    push_open_declarations(&parsed[0].0, &parsed[0].1, &mut symbols);
    for sibling_name in facade_opens {
        collect_open_sibling_exports(sibling_name, parsed, &mut visited, &mut symbols);
    }
    ModuleExports { symbols }
}

fn collect_open_sibling_exports(
    sibling_name: &str,
    parsed: &[(PathBuf, Program)],
    visited: &mut BTreeSet<String>,
    symbols: &mut Vec<ExportedSymbol>,
) {
    if !visited.insert(sibling_name.to_owned()) {
        return;
    }
    let Some((path, program)) = parsed
        .iter()
        .skip(1)
        .find(|(path, _)| path.file_stem().and_then(|stem| stem.to_str()) == Some(sibling_name))
    else {
        return;
    };
    push_open_declarations(path, program, symbols);
    for declaration in &program.declarations {
        if let TopLevelDecl::OpenSibling(open) = declaration
            && !open.unit
        {
            collect_open_sibling_exports(&open.name, parsed, visited, symbols);
        }
    }
}

/// Exports every declaration of `program` that is marked `open`.
fn push_open_declarations(path: &Path, program: &Program, symbols: &mut Vec<ExportedSymbol>) {
    for declaration in &program.declarations {
        if let Some((kind, name)) = export_identity(declaration)
            && declaration_is_open(declaration)
        {
            symbols.push(ExportedSymbol {
                kind: kind.to_owned(),
                name,
                source: path.to_owned(),
                target: target_selector(declaration).map(str::to_owned),
            });
        }
    }
}

pub(super) fn declaration_is_open(declaration: &TopLevelDecl) -> bool {
    match declaration {
        TopLevelDecl::Constant(value) => value.is_open,
        TopLevelDecl::Verb(value) => value.is_open,
        TopLevelDecl::ExternalVerb(value) => value.is_open,
        TopLevelDecl::Struct(value) => value.is_open,
        TopLevelDecl::Pack(value) => value.is_open,
        TopLevelDecl::Serialize(value) => value.is_open,
        TopLevelDecl::Enum(value) => value.is_open,
        TopLevelDecl::Role(value) => value.is_open,
        TopLevelDecl::Perform(value) => value.is_open,
        TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_) => false,
    }
}
