use crate::diagnostics::DiagnosticCode;
use crate::lexer::SourceSpan;
use crate::modules::ScopeViolation;
use crate::modules::{
    ImportTargetCause, ImportTargetFailure, ModuleError, ModuleResolutionError, PrivateCause,
};

use crate::diagnostics::DiagnosticRelatedLocation;

use super::{Diagnostic, DiagnosticPhase, lex_diagnostic, parse_diagnostic, semantic_diagnostic};

/// Converts a module, import, or facade failure into the shared diagnostic model.
///
/// Resolution failures use the stable `E1100`–`E1108` module range; import paths
/// and selections that name nothing use `E1100`, `E1158` and `E1159`. Test layout
/// failures use `E1143` and `E1144`. Visibility
/// failures use `E1109`; hierarchical scope failures use `E1119`; conflicting facade openings use `E1137`; configuration policy failures use `E1113`–`E1114`. Nested
/// lexical, parser, and semantic failures retain their subsystem code while
/// gaining the module source path when one is available.
pub fn module_diagnostic(error: &ModuleError) -> Diagnostic {
    match error {
        ModuleError::Resolution(error) => resolution_diagnostic(error),
        // A lexical failure always carries its errors: a module source is
        // reported as `ModuleError::Lex` only when the scanner found some.
        ModuleError::Lex { path, errors } => lex_diagnostic(
            errors.first().expect("a module lexical failure carries at least one error"),
        )
        .with_source_path(path.display().to_string()),
        ModuleError::Parse { path, error: parse_error } => {
            parse_diagnostic(parse_error).with_source_path(path.display().to_string())
        }
        ModuleError::DuplicateDeclaration(duplicate) => duplicate_diagnostic(error, duplicate),
        ModuleError::PrivateDeclarationAccess { .. } => private_access_diagnostic(error),
        ModuleError::ConflictingOpening { span, facade: path, .. } => {
            module_error(visibility_code(error), error.to_string(), *span)
                .with_source_path(path.display().to_string())
        }
        ModuleError::OutOfScopeReference(violation) => {
            let diagnostic =
                module_error(visibility_code(error), error.to_string(), violation.span);
            if violation.path.as_os_str().is_empty() {
                diagnostic
            } else {
                diagnostic.with_source_path(violation.path.display().to_string())
            }
        }
        ModuleError::ImportTarget(failure) => import_target_diagnostic(failure),
        ModuleError::ConfigurationImport { .. }
        | ModuleError::ConfigurationRuntimeDeclaration { .. }
        | ModuleError::Read { .. }
        | ModuleError::TestVerbInProduction { .. } => located_failure_diagnostic(error),
        ModuleError::UnknownSiblingModule { .. }
        | ModuleError::SymbolCollision { .. }
        | ModuleError::ImportBindingCollision { .. } => unlocated_failure_diagnostic(error),
        ModuleError::Semantic(error) => semantic_diagnostic(error),
    }
}

/// Failures that name one module source file.
fn located_failure_diagnostic(error: &ModuleError) -> Diagnostic {
    match error {
        ModuleError::ConfigurationImport { span, path, .. } => {
            module_error(DiagnosticCode::MODULE_CONFIGURATION_IMPORT, error.to_string(), *span)
                .with_source_path(path.display().to_string())
        }
        ModuleError::ConfigurationRuntimeDeclaration { span, path, .. } => module_error(
            DiagnosticCode::MODULE_CONFIGURATION_RUNTIME_DECLARATION,
            error.to_string(),
            *span,
        )
        .with_source_path(path.display().to_string()),
        ModuleError::Read { path, .. } => module_error(
            DiagnosticCode::MODULE_READ_FAILURE,
            error.to_string(),
            SourceSpan::new(0, 0),
        )
        .with_source_path(path.display().to_string()),
        ModuleError::TestVerbInProduction { path, span, .. } => {
            module_error(DiagnosticCode::MODULE_TEST_VERB_IN_PRODUCTION, error.to_string(), *span)
                .with_source_path(path.display().to_string())
        }
        _ => unreachable!("located failure diagnostic received another module error"),
    }
}

/// Failures between declarations, reported without a source file of their own.
fn unlocated_failure_diagnostic(error: &ModuleError) -> Diagnostic {
    match error {
        ModuleError::UnknownSiblingModule { .. } => module_error(
            DiagnosticCode::MODULE_UNKNOWN_SIBLING,
            error.to_string(),
            SourceSpan::new(0, 0),
        ),
        ModuleError::SymbolCollision { .. } => module_error(
            DiagnosticCode::MODULE_SYMBOL_COLLISION,
            error.to_string(),
            SourceSpan::new(0, 0),
        ),
        ModuleError::ImportBindingCollision { first, second, .. } => module_error(
            DiagnosticCode::MODULE_IMPORT_BINDING_COLLISION,
            error.to_string(),
            *second,
        )
        .with_related_location(DiagnosticRelatedLocation::new(
            None,
            *first,
            "first import binding is here",
        )),
        _ => unreachable!("unlocated failure diagnostic received another module error"),
    }
}

fn duplicate_diagnostic(
    error: &ModuleError,
    duplicate: &crate::modules::DuplicateDeclaration,
) -> Diagnostic {
    module_error(
        DiagnosticCode::MODULE_DUPLICATE_DECLARATION,
        error.to_string(),
        duplicate.second.span,
    )
    .with_source_path(duplicate.second.path.display().to_string())
    .with_related_location(DiagnosticRelatedLocation::new(
        Some(duplicate.first.path.display().to_string()),
        duplicate.first.span,
        "first declaration is here",
    ))
}

fn private_access_diagnostic(error: &ModuleError) -> Diagnostic {
    let ModuleError::PrivateDeclarationAccess { symbol, span, facade, cause, .. } = error else {
        unreachable!("private access diagnostic received another module error")
    };
    module_error(DiagnosticCode::MODULE_PRIVATE_DECLARATION_ACCESS, error.to_string(), *span)
        .with_source_path(facade.display().to_string())
        .with_suggestion(match &**cause {
            PrivateCause::NotOpen => {
                format!("mark `{symbol}` as `open` in its module to export it")
            }
            PrivateCause::UnitOnly { entry, facade } => format!(
                "`{symbol}` is already `open`, but the facade exports `{entry}` only to its unit; to export it, change `open unit {entry};` to `open {entry};` in `{}`",
                facade.display()
            ),
            PrivateCause::NotOpened { entry, facade } => format!(
                "`{symbol}` is already `open`, but the facade does not export `{entry}`; to export it, add `open {entry};` to `{}`",
                facade.display()
            ),
        })
}

fn visibility_code(error: &ModuleError) -> DiagnosticCode {
    match error {
        ModuleError::ConflictingOpening { .. } => DiagnosticCode::MODULE_CONFLICTING_OPENING,
        ModuleError::OutOfScopeReference(violation) => match violation.reason {
            ScopeViolation::AmbiguousName { .. } => DiagnosticCode::AMBIGUOUS_UNQUALIFIED_NAME,
            _ => DiagnosticCode::MODULE_OUT_OF_SCOPE_REFERENCE,
        },
        _ => DiagnosticCode::MODULE_PRIVATE_DECLARATION_ACCESS,
    }
}

/// An import path or selection that names nothing (ADR-0110, 2026-12-08): a
/// path segment that is a declaration or a file is `E1158` (REQ-MOD-0015), one
/// that names nothing is `E1100` (REQ-MOD-0016), and a selection of a name the
/// module does not export, or of one name twice, is `E1159` (REQ-MOD-0018,
/// REQ-MOD-0019).
fn import_target_diagnostic(failure: &ImportTargetFailure) -> Diagnostic {
    let code = match failure.cause {
        ImportTargetCause::Declaration { .. } | ImportTargetCause::FileOfModule => {
            DiagnosticCode::IMPORT_PATH_NOT_A_MODULE
        }
        ImportTargetCause::NoMember => DiagnosticCode::MODULE_PATH_UNRESOLVED,
        ImportTargetCause::NotExported { .. } | ImportTargetCause::SelectedTwice => {
            DiagnosticCode::IMPORT_SELECTION_NOT_EXPORTED
        }
    };
    let diagnostic = module_error(code, failure.to_string(), failure.span);
    if failure.path.as_os_str().is_empty() {
        diagnostic
    } else {
        diagnostic.with_source_path(failure.path.display().to_string())
    }
}

fn resolution_diagnostic(error: &ModuleResolutionError) -> Diagnostic {
    let (code, path) = match error {
        ModuleResolutionError::InvalidPath(_)
        | ModuleResolutionError::StandardLibraryUnavailable(_) => {
            (DiagnosticCode::MODULE_PATH_UNRESOLVED, None)
        }
        ModuleResolutionError::MissingFacade { expected, .. } => {
            (DiagnosticCode::MODULE_MISSING_FACADE, Some(expected.display().to_string()))
        }
        ModuleResolutionError::IncompatibleRuntime { expected, .. } => {
            (DiagnosticCode::MODULE_INCOMPATIBLE_RUNTIME, Some(expected.display().to_string()))
        }
        ModuleResolutionError::AmbiguousModule { directory, .. } => {
            (DiagnosticCode::MODULE_AMBIGUOUS_MODULE, Some(directory.display().to_string()))
        }
        ModuleResolutionError::BypassesFacade { facade, .. }
        | ModuleResolutionError::UnopenedChild { facade, .. } => {
            (DiagnosticCode::MODULE_BYPASSES_FACADE, Some(facade.display().to_string()))
        }
        ModuleResolutionError::Io { path, .. } => {
            (DiagnosticCode::MODULE_IO_FAILURE, Some(path.display().to_string()))
        }
        ModuleResolutionError::TestLayout { path, .. } => {
            (DiagnosticCode::MODULE_TEST_LAYOUT, Some(path.display().to_string()))
        }
    };
    let diagnostic = module_error(code, error.to_string(), SourceSpan::new(0, 0));
    match path {
        Some(path) => diagnostic.with_source_path(path),
        None => diagnostic,
    }
}

fn module_error(code: DiagnosticCode, message: String, span: SourceSpan) -> Diagnostic {
    Diagnostic::error(code.as_str(), span, message).with_phase(DiagnosticPhase::Module)
}
