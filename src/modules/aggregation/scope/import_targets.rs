//! What the path and the selection of an import name (ADR-0110, 2026-12-08).
//!
//! A path reaches a module, the place where declarations live; a selection
//! picks the declarations of that module that take part. A path segment that
//! is a declaration or a file, and a selected name that the module does not
//! export, name nothing that can take part, and the failure says what the
//! source most likely meant.

use std::collections::{BTreeSet, HashSet};

use crate::ast::{ImportDecl, TopLevelDecl};
use crate::lexer::SourceSpan;
use crate::modules::ResolvedModule;

use super::super::exports::{exported_declarations, exports_module_with_overlays};
use super::super::import_target::{ImportTargetCause, ImportTargetFailure};
use super::super::types::ModuleError;
use super::external_imports::ImportContext;

/// Why `segment` of an import path is not a child module of `parent`: a file
/// of `parent` or a declaration it exports is `E1158`, anything else `E1100`.
///
/// REQ-MOD-0015, REQ-MOD-0016
pub(super) fn not_a_child_module(
    context: &ImportContext<'_>,
    parent: &ResolvedModule,
    segment: &str,
    span: SourceSpan,
) -> ModuleError {
    let module = parent.module_path();
    let is_file = parent
        .siblings()
        .iter()
        .any(|path| path.file_stem().and_then(|stem| stem.to_str()) == Some(segment));
    let cause = if is_file {
        ImportTargetCause::FileOfModule
    } else {
        match exported_declarations(context.resolver, module, context.overlays) {
            Ok(exports) => exports
                .iter()
                .find(|export| export.symbol.name == segment && export.symbol.kind != "perform")
                .map_or(ImportTargetCause::NoMember, |export| ImportTargetCause::Declaration {
                    kind: declaration_kind(&export.declaration),
                }),
            Err(error) => return error,
        }
    };
    failure(context, module, segment, cause, span)
}

/// The kind of an exported declaration, in the words of the language.
fn declaration_kind(declaration: &TopLevelDecl) -> &'static str {
    match declaration {
        TopLevelDecl::Verb(_) => "verb",
        TopLevelDecl::ExternalVerb(verb) if verb.intrinsic().is_some() => "verb",
        TopLevelDecl::ExternalVerb(_) => "external verb",
        TopLevelDecl::Struct(_) => "struct",
        TopLevelDecl::Enum(_) => "enum",
        TopLevelDecl::Pack(_) => "pack",
        TopLevelDecl::Role(_) => "role",
        TopLevelDecl::Constant(_) => "constant",
        _ => "declaration",
    }
}

/// Rejects a selection of an import of a whole unit that names a declaration
/// the unit does not export, or one name twice. A unit whose exports cannot be
/// read is left to the unit loader, which reports why.
///
/// REQ-MOD-0018, REQ-MOD-0019
pub(super) fn reject_unit_selection(
    context: &ImportContext<'_>,
    import: &ImportDecl,
    path: &str,
) -> Result<(), ModuleError> {
    if import.selected.is_empty() {
        return Ok(());
    }
    if context.friends.contains(path) {
        return reject_invalid_selection(context, import, None);
    }
    let Ok(names) = export_names(context, path) else {
        return Ok(());
    };
    reject_invalid_selection(context, import, Some(&names))
}

/// The names that the module `path` exports.
pub(super) fn export_names(
    context: &ImportContext<'_>,
    path: &str,
) -> Result<BTreeSet<String>, ModuleError> {
    Ok(exports_module_with_overlays(context.resolver, path, context.overlays)?
        .symbols
        .into_iter()
        .map(|symbol| symbol.name)
        .collect())
}

/// Rejects a selected name that is not in `exports` (`None` for a friend of a
/// test plan, which sees private declarations too), and a name selected twice.
///
/// REQ-MOD-0018, REQ-MOD-0019
pub(super) fn reject_invalid_selection(
    context: &ImportContext<'_>,
    import: &ImportDecl,
    exports: Option<&BTreeSet<String>>,
) -> Result<(), ModuleError> {
    let mut seen = HashSet::new();
    for name in &import.selected {
        let cause = if !seen.insert(name.as_str()) {
            ImportTargetCause::SelectedTwice
        } else if let Some(exports) = exports.filter(|exports| !exports.contains(name)) {
            let suggestion =
                crate::semantic::closest_name(name, exports.iter().map(String::as_str));
            ImportTargetCause::NotExported { suggestion }
        } else {
            continue;
        };
        return Err(failure(context, &import.path, name, cause, import.span));
    }
    Ok(())
}

fn failure(
    context: &ImportContext<'_>,
    module: &str,
    name: &str,
    cause: ImportTargetCause,
    span: SourceSpan,
) -> ModuleError {
    ModuleError::ImportTarget(Box::new(ImportTargetFailure {
        module: module.to_owned(),
        name: name.to_owned(),
        cause,
        path: context.report_path.to_owned(),
        span,
    }))
}
