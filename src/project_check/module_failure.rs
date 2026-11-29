//! Reports a module failure at the file that is at fault.
//!
//! A failure about a whole module file is reported as
//! `<file>: error[E####]: message`, never at an invented `1:1`. A facade that
//! names a sibling that does not exist is reported on the facade, at its `open`
//! line; a file that cannot be read, on that file. A module that cannot be
//! found at all is reported on the file that imports it.

use std::path::Path;

use crate::ast::{Program, TopLevelDecl};
use crate::diagnostics::{Diagnostic, module_diagnostic};
use crate::lexer::SourceSpan;
use crate::modules::{ModuleError, ModuleResolutionError};
use crate::session::CompilationSession;

use super::finding::{Finding, FindingOrigin};
use super::source_findings::{
    mapped_finding, parse_diagnostic_with_fixes, semantic_diagnostic_with_fixes,
};

/// The finding of a failure about a whole module file, or `None` when the
/// failure has a source location of its own. `fallback_path` names the file
/// when the failure itself names none.
pub(crate) fn file_failure_finding(
    session: &CompilationSession,
    fallback_path: &Path,
    error: &ModuleError,
) -> Option<Finding> {
    let diagnostic = module_diagnostic(error);
    match error {
        ModuleError::UnknownSiblingModule { sibling, facade, .. } => {
            Some(unknown_sibling_finding(session, facade, sibling, diagnostic))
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

/// The finding of a module failure: at its file when it is about a whole file,
/// at its source location otherwise. `fallback_source` is the text of
/// `fallback_path`, when it is known.
///
/// `programs` are the programs a semantic failure was found in; they let the
/// finding carry the fixes that need a declaration (a struct, an enum, a verb).
pub(crate) fn module_failure_finding(
    session: &CompilationSession,
    fallback_path: &Path,
    fallback_source: Option<&str>,
    error: &ModuleError,
    programs: &[&Program],
) -> Finding {
    let source_map = session.source_map();
    file_failure_finding(session, fallback_path, error).unwrap_or_else(|| {
        let diagnostic = match error {
            ModuleError::Parse { error: parse_error, path } => {
                parse_diagnostic_with_fixes(source_map, parse_error)
                    .with_source_path(path.display().to_string())
            }
            ModuleError::Semantic(semantic_error) => {
                semantic_diagnostic_with_fixes(source_map, semantic_error, programs)
            }
            _ => module_diagnostic(error),
        };
        mapped_finding(source_map, fallback_path, fallback_source, diagnostic)
    })
}

fn unlocated_finding(path: Option<&str>, fallback_path: &Path, diagnostic: Diagnostic) -> Finding {
    let path = path.map_or_else(|| fallback_path.display().to_string(), str::to_owned);
    Finding::unlocated(Some(&path), diagnostic)
}

fn unknown_sibling_finding(
    session: &CompilationSession,
    facade: &Path,
    sibling: &str,
    diagnostic: Diagnostic,
) -> Finding {
    let facade_source = session.source_map().lock().source_of(facade).map(str::to_owned);
    let located = facade_source.and_then(|source| {
        let offset = open_sibling_offset(session, facade, &source, sibling)?;
        let span = SourceSpan::new(offset, offset);
        Some((source, diagnostic.clone().with_span(span)))
    });
    match located {
        Some((source, located)) => {
            Finding::located(facade, source, located, FindingOrigin::ModuleFile)
        }
        None => Finding::unlocated(Some(&facade.display().to_string()), diagnostic),
    }
}

/// The byte offset of the `open <sibling>;` declaration of a facade.
/// The facade is read through the session, which parsed it when the module
/// was loaded; the offset is relative to the facade, not to the source map.
fn open_sibling_offset(
    session: &CompilationSession,
    facade: &Path,
    source: &str,
    sibling: &str,
) -> Option<usize> {
    let program = session.parse(facade, source).program().ok()?;
    let mapped = program.declarations.iter().find_map(|declaration| match declaration {
        TopLevelDecl::OpenSibling(open) if open.name == sibling => Some(open.span),
        _ => None,
    })?;
    let location =
        session.source_map().lock().location(SourceSpan::new(mapped.start, mapped.start));
    location.map(|location| location.span.start)
}
