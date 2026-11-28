//! Reports a module failure at the file that is at fault.
//!
//! A failure about a whole module file is reported as
//! `<file>: error[E####]: message`, never at an invented `1:1`. A facade that
//! names a sibling that does not exist is reported on the facade, at its `open`
//! line; a file that cannot be read, on that file. A module that cannot be
//! found at all is reported on the file that imports it.

use std::path::Path;

use crate::SharedSourceMap;
use crate::ast::TopLevelDecl;
use crate::diagnostics::{Diagnostic, module_diagnostic};
use crate::lexer::{SourceSpan, scan};
use crate::modules::{ModuleError, ModuleResolutionError};

use super::diagnostics::mapped_finding;
use super::reporting::{ColorPolicy, Finding, FindingSink, TerminalSink};

/// The finding of a failure about a whole module file, or `None` when the
/// failure has a source location of its own. `fallback_path` names the file
/// when the failure itself names none.
pub(super) fn file_failure_finding(
    source_map: &SharedSourceMap,
    fallback_path: &Path,
    error: &ModuleError,
) -> Option<Finding> {
    let diagnostic = module_diagnostic(error);
    match error {
        ModuleError::UnknownSiblingModule { sibling, facade, .. } => {
            Some(unknown_sibling_finding(source_map, facade, sibling, diagnostic))
        }
        // The module is not there to be read, so the file at fault is the one
        // that imports it; the message names the path that is missing.
        // An import path with no usable form is reported at the importing file.
        ModuleError::Resolution(
            ModuleResolutionError::InvalidPath(_)
            | ModuleResolutionError::StandardLibraryUnavailable(_),
        ) => None,
        ModuleError::Resolution(_) => Some(unlocated_finding(None, fallback_path, diagnostic)),
        ModuleError::Read { .. } => {
            let path = diagnostic.source_path().map(str::to_owned);
            Some(unlocated_finding(path.as_deref(), fallback_path, diagnostic))
        }
        _ => None,
    }
}

/// The line to print for a failure about a whole module file, or `None` when
/// the failure has a source location of its own.
pub(super) fn file_failure_line(
    source_map: &SharedSourceMap,
    fallback_path: &Path,
    error: &ModuleError,
) -> Option<String> {
    file_failure_finding(source_map, fallback_path, error).map(|finding| finding.render(false))
}

/// The finding of a module failure: at its file when it is about a whole file,
/// at its source location otherwise. `fallback_source` is the text of
/// `fallback_path`, when it is known.
pub(super) fn module_failure_finding(
    source_map: &SharedSourceMap,
    fallback_path: &Path,
    fallback_source: Option<&str>,
    error: &ModuleError,
) -> Finding {
    file_failure_finding(source_map, fallback_path, error).unwrap_or_else(|| {
        mapped_finding(source_map, fallback_path, fallback_source, module_diagnostic(error))
    })
}

/// Prints a module failure on the terminal.
pub(super) fn report_module_failure(
    source_map: &SharedSourceMap,
    fallback_path: &Path,
    fallback_source: &str,
    error: &ModuleError,
) {
    TerminalSink.report(module_failure_finding(
        source_map,
        fallback_path,
        Some(fallback_source),
        error,
    ));
}

fn unlocated_finding(path: Option<&str>, fallback_path: &Path, diagnostic: Diagnostic) -> Finding {
    let path = path.map_or_else(|| fallback_path.display().to_string(), str::to_owned);
    Finding::unlocated(Some(&path), diagnostic)
}

fn unknown_sibling_finding(
    source_map: &SharedSourceMap,
    facade: &Path,
    sibling: &str,
    diagnostic: Diagnostic,
) -> Finding {
    let located = source_map.lock().source_of(facade).and_then(|source| {
        let offset = open_sibling_offset(source, sibling)?;
        let span = SourceSpan::new(offset, offset);
        Some((source.to_owned(), diagnostic.clone().with_span(span)))
    });
    match located {
        Some((source, located)) => Finding::located(facade, source, located, ColorPolicy::Never),
        None => Finding::unlocated(Some(&facade.display().to_string()), diagnostic),
    }
}

/// The byte offset of the `open <sibling>;` declaration of a facade.
fn open_sibling_offset(source: &str, sibling: &str) -> Option<usize> {
    let (tokens, errors) = scan(source);
    if !errors.is_empty() {
        return None;
    }
    let program = crate::parser::parse(tokens).ok()?;
    program.declarations.iter().find_map(|declaration| match declaration {
        TopLevelDecl::OpenSibling(open) if open.name == sibling => Some(open.span.start),
        _ => None,
    })
}
