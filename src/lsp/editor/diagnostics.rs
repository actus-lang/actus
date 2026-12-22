use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::ast::Program;
use crate::configuration::CompilerConfiguration;
use crate::configuration::LoadPolicy;
use crate::diagnostics::{
    Diagnostic, DiagnosticSeverity, lex_diagnostic, parse_diagnostic, parse_error_fixes,
    render_diagnostic, semantic_diagnostic, semantic_error_fixes, sort_diagnostics,
};
use crate::lexer::{SourceSpan, TokenKind, scan};
use crate::parser::{ParseError, ParseErrorKind, parse};
use crate::project::check::OpenSources;
use crate::semantic::{SemanticError, analyze, filter_program_for_target_checked};
use crate::source_map::canonical_path;
use crate::target::TargetSpec;

use super::documents::DocumentStore;
use super::package_analysis::{PackageAnalysis, analyze_package};
use super::package_failure::{FailureContext, ForeignDiagnostics, PlacedFailure, place_findings};
use super::position::{LineIndex, LspRange};
use super::protocol::{LspDiagnostic, LspLocation, LspRelatedInformation};
use super::uri::{file_uri_to_path, path_to_file_uri};

const MAX_DIAGNOSTICS: usize = 512;

/// Analyzes one document and converts the shared diagnostic model to LSP values.
///
/// `uri` identifies the document, `source` is the current document text, and
/// `overlays` supplies unsaved sibling modules for package-aware analysis.
/// The returned diagnostics preserve code, severity, and source range while
/// rendering the human-readable message through the shared text renderer.
pub fn analyze_document(
    uri: &str,
    source: &str,
    overlays: &std::collections::HashMap<PathBuf, String>,
) -> Vec<LspDiagnostic> {
    let target = TargetSpec::host().expect("host target must be supported");
    let overlays = OpenSources::of_texts(overlays.clone());
    analyze_document_for_target(uri, source, &overlays, &target)
}

/// The diagnostics of one document, in the document itself. A failure found in
/// another file is reported here as the import-site diagnostic only; the
/// failure itself belongs to that file (see [`analyze_document_files`]).
pub(in crate::lsp) fn analyze_document_for_target(
    uri: &str,
    source: &str,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> Vec<LspDiagnostic> {
    analyze_document_files(uri, source, overlays, target).own
}

/// The published diagnostics of one analysis: those of the document and, per
/// file URI in order, those of the other files its failure was found in.
pub(in crate::lsp) struct AnalyzedFiles {
    pub(in crate::lsp) own: Vec<LspDiagnostic>,
    pub(in crate::lsp) others: Vec<(String, Vec<LspDiagnostic>)>,
}

/// Analyzes one document and places every diagnostic on the file it belongs
/// to, with its range computed from the text of that file (BUG-0175).
pub(in crate::lsp) fn analyze_document_files(
    uri: &str,
    source: &str,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> AnalyzedFiles {
    let found = document_findings(uri, source, overlays, target);
    placed_diagnostics(source, overlays, found)
}

/// [`analyze_document_files`] for an open document of `store`: the package
/// analysis is the one the store keeps for the document's version, so the
/// diagnostics and the semantic queries of a version share one analysis.
pub(in crate::lsp) fn analyze_stored_document(
    store: &DocumentStore,
    uri: &str,
    source: &str,
    target: &TargetSpec,
) -> AnalyzedFiles {
    let overlays = store.source_overlays();
    let package = |program: &Program| store.package_analysis(uri, target, program);
    let mut found = collect_diagnostics(uri, source, target, store.load_policy(), &package);
    found.own.truncate(MAX_DIAGNOSTICS);
    placed_diagnostics(source, &overlays, found)
}

fn placed_diagnostics(
    source: &str,
    overlays: &OpenSources,
    found: DocumentFindings,
) -> AnalyzedFiles {
    let index = LineIndex::new(source);
    let own = found
        .own
        .iter()
        .map(|diagnostic| to_lsp_diagnostic(source, &index, diagnostic, overlays))
        .collect();
    let mut others: Vec<(String, Vec<LspDiagnostic>)> =
        found.foreign.iter().map(|file| foreign_diagnostics(file, overlays)).collect();
    others.sort_by(|first, second| first.0.cmp(&second.0));
    AnalyzedFiles { own, others }
}

fn foreign_diagnostics(
    file: &ForeignDiagnostics,
    overlays: &OpenSources,
) -> (String, Vec<LspDiagnostic>) {
    let index = LineIndex::new(&file.source);
    let diagnostics = file
        .diagnostics
        .iter()
        .map(|diagnostic| to_lsp_diagnostic(&file.source, &index, diagnostic, overlays))
        .collect();
    (path_to_file_uri(&file.path), diagnostics)
}

/// The diagnostics of a document and of the other files they were found in.
pub(super) struct DocumentFindings {
    pub(super) own: Vec<Diagnostic>,
    pub(super) foreign: Vec<ForeignDiagnostics>,
}

impl DocumentFindings {
    fn own(own: Vec<Diagnostic>) -> Self {
        Self { own, foreign: Vec::new() }
    }
}

/// The diagnostics of one document in the shared model, each with the fixes
/// `actus check` offers for it (ADR-0127), and the diagnostics of the other
/// files the failure was found in. The own list is bounded like the published
/// list.
///
/// The fixes are computed by the same pure functions as the command line, from
/// the document text given here, so unsaved edits are what the fixes see. A
/// code action recomputes them from the current text instead of reading a
/// cache that an edit could leave stale.
pub(super) fn document_findings(
    uri: &str,
    source: &str,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> DocumentFindings {
    let package = |program: &Program| analyze_package(uri, program, overlays, target).map(Arc::new);
    let mut found = collect_diagnostics(uri, source, target, overlays.policy(), &package);
    found.own.truncate(MAX_DIAGNOSTICS);
    found
}

/// The diagnostics of an open document of `store`, with the package
/// analysis the store keeps for its version.
pub(super) fn stored_document_diagnostics(
    store: &DocumentStore,
    uri: &str,
    source: &str,
    target: &TargetSpec,
) -> Vec<Diagnostic> {
    let package = |program: &Program| store.package_analysis(uri, target, program);
    let mut found = collect_diagnostics(uri, source, target, store.load_policy(), &package);
    found.own.truncate(MAX_DIAGNOSTICS);
    found.own
}

/// Where the package analysis of a document comes from: a fresh analysis, or
/// the one a store kept for the version of the document.
type PackageSource<'a> = &'a dyn Fn(&Program) -> Option<Arc<PackageAnalysis>>;

fn collect_diagnostics(
    uri: &str,
    source: &str,
    target: &TargetSpec,
    policy: &LoadPolicy,
    package: PackageSource<'_>,
) -> DocumentFindings {
    if !is_actus_source(uri) {
        return DocumentFindings::own(Vec::new());
    }
    let (tokens, lex_errors) = scan(source);
    if !lex_errors.is_empty() {
        let mut diagnostics: Vec<Diagnostic> = lex_errors.iter().map(lex_diagnostic).collect();
        sort_diagnostics(&mut diagnostics);
        return DocumentFindings::own(diagnostics);
    }
    let program = match parse(tokens) {
        Ok(program) => program,
        Err(error) => {
            return DocumentFindings::own(vec![recovered_parse_diagnostic(source, &error)]);
        }
    };
    if let Some(analysis) = package(&program) {
        let mut found = package_diagnostics(&analysis, &program);
        if found.own.is_empty() {
            found.own.extend(stack_limit_target_diagnostic(uri, &program, target, policy));
        }
        sort_diagnostics(&mut found.own);
        return found;
    }
    let program = match filter_program_for_target_checked(&program, target) {
        Ok(program) => program,
        Err(error) => return DocumentFindings::own(vec![semantic_diagnostic(&error)]),
    };
    if let Err(error) = analyze(&program) {
        return DocumentFindings::own(vec![semantic_diagnostic_with_fixes(
            &error,
            &[&program],
            source,
        )]);
    }
    DocumentFindings::own(
        stack_limit_target_diagnostic(uri, &program, target, policy).into_iter().collect(),
    )
}

/// Whether the document is Actus source: a manifest, a lockfile or any other file
/// a client sends is not analyzed as a program (REQ-DIAG-0017).
fn is_actus_source(uri: &str) -> bool {
    file_uri_to_path(uri)
        .is_none_or(|path| path.extension().is_some_and(|extension| extension == "act"))
}

/// The `E1863` finding `actus check` reports when the document declares
/// `meta stack_limit` and the selected backend cannot prove it for `target`.
/// The backend comes from the configuration of the document's package.
fn stack_limit_target_diagnostic(
    uri: &str,
    program: &crate::ast::Program,
    target: &TargetSpec,
    policy: &LoadPolicy,
) -> Option<Diagnostic> {
    let path = file_uri_to_path(uri)?;
    let configuration =
        CompilerConfiguration::from_input_path_with_lockfile_policy(&path, policy).ok()?;
    let backend = configuration.native_backend().backend().name();
    let targeted = filter_program_for_target_checked(program, target).ok()?;
    crate::semantic::validate_stack_limit_backend_target(&targeted, target, backend)
        .err()
        .map(|error| semantic_diagnostic(&error))
}

/// The diagnostics of a package analysis, each placed on the file that holds
/// it (BUG-0175). A failure of the document carries the fixes computed from
/// the document's own program: the fix producers check the tokens under the
/// error span, so a failure that belongs to another file gets no fix.
fn package_diagnostics(analysis: &PackageAnalysis, program: &Program) -> DocumentFindings {
    let Err(findings) = &analysis.package.outcome else {
        return DocumentFindings::own(Vec::new());
    };
    let context = FailureContext {
        session: &analysis.package.session,
        opened: &analysis.opened,
        program,
        project_root: &analysis.package.project_root,
        module_roots: &analysis.package.module_roots,
    };
    let PlacedFailure { own, foreign } = place_findings(findings, &context);
    DocumentFindings { own, foreign }
}

fn semantic_diagnostic_with_fixes(
    error: &SemanticError,
    programs: &[&Program],
    source: &str,
) -> Diagnostic {
    semantic_error_fixes(error, programs, source, 0)
        .into_iter()
        .fold(semantic_diagnostic(error), Diagnostic::with_fix)
}

fn clamp_span(span: crate::lexer::SourceSpan, source_length: usize) -> crate::lexer::SourceSpan {
    let start = span.start.min(source_length);
    let end = span.end.min(source_length).max(start);
    crate::lexer::SourceSpan::new(start, end)
}

fn recovered_parse_diagnostic(source: &str, error: &ParseError) -> Diagnostic {
    let diagnostic = parse_error_fixes(error, source, 0)
        .into_iter()
        .fold(parse_diagnostic(error), Diagnostic::with_fix);
    if matches!(
        error.kind,
        ParseErrorKind::UnexpectedEndOfInput { .. }
            | ParseErrorKind::UnexpectedToken { found: TokenKind::Eof, .. }
    ) {
        diagnostic.with_span(SourceSpan::new(source.len(), source.len()))
    } else {
        diagnostic
    }
}

/// The published form of `diagnostic`, which belongs to the file whose text is
/// `source`. `overlays` holds the text of the open documents, which a related
/// location in another file is read from before the file on disk.
pub(super) fn to_lsp_diagnostic(
    source: &str,
    index: &LineIndex,
    diagnostic: &Diagnostic,
    overlays: &OpenSources,
) -> LspDiagnostic {
    let span = clamp_span(diagnostic.span(), source.len());
    let start = index.position(source, span.start);
    let end = index.position(source, span.end.max(span.start));
    LspDiagnostic {
        range: LspRange { start, end },
        severity: lsp_severity(diagnostic.severity()),
        code: Some(diagnostic.code().to_owned()),
        source: Some("actus".to_owned()),
        message: render_diagnostic(source, diagnostic),
        related_information: diagnostic
            .related_locations()
            .iter()
            .map(|location| related_information(source, diagnostic, location, overlays))
            .collect(),
    }
}

fn related_information(
    source: &str,
    diagnostic: &Diagnostic,
    location: &crate::diagnostics::DiagnosticRelatedLocation,
    overlays: &OpenSources,
) -> LspRelatedInformation {
    let related_source = location
        .source_path()
        .and_then(|path| open_or_disk_text(Path::new(path), overlays))
        .unwrap_or_else(|| source.to_owned());
    let related_index = LineIndex::new(&related_source);
    let span = clamp_span(location.span(), related_source.len());
    let uri =
        location.source_path().map_or_else(String::new, |path| path_to_file_uri(Path::new(path)));
    LspRelatedInformation {
        location: LspLocation {
            uri: if uri.is_empty() {
                diagnostic
                    .source_path()
                    .map_or_else(String::new, |path| path_to_file_uri(Path::new(path)))
            } else {
                uri
            },
            range: LspRange {
                start: related_index.position(&related_source, span.start),
                end: related_index.position(&related_source, span.end),
            },
        },
        message: location.message().to_owned(),
    }
}

/// The text of `path`: the open document when there is one, the file on disk
/// otherwise.
fn open_or_disk_text(path: &Path, overlays: &OpenSources) -> Option<String> {
    let open = overlays.get(path).or_else(|| {
        overlays
            .iter()
            .find(|(open, _)| canonical_path(open) == canonical_path(path))
            .map(|(_, text)| text)
    });
    open.cloned().or_else(|| fs::read_to_string(path).ok())
}

fn lsp_severity(severity: DiagnosticSeverity) -> u8 {
    match severity {
        DiagnosticSeverity::Error => 1,
        DiagnosticSeverity::Warning => 2,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{ForeignDiagnostics, foreign_diagnostics, lsp_severity, to_lsp_diagnostic};
    use crate::diagnostics::{Diagnostic, DiagnosticSeverity};
    use crate::lexer::SourceSpan;
    use crate::lsp::workspace::position::LineIndex;
    use crate::project::check::OpenSources;

    #[test]
    fn maps_diagnostic_severity_to_lsp_values() {
        assert_eq!(lsp_severity(DiagnosticSeverity::Error), 1);
        assert_eq!(lsp_severity(DiagnosticSeverity::Warning), 2);
    }

    /// BUG-0175
    #[test]
    fn a_span_past_the_opened_file_is_converted_with_the_text_of_its_own_file() {
        let opened = "import a;\n";
        let other = "line one\nline two\n    return missing();\n";
        let offset = other.find("missing").expect("offset in the other file");
        assert!(offset > opened.len(), "the span lies past the end of the opened file");
        let error = Diagnostic::error(
            crate::diagnostics::DiagnosticCode::UNKNOWN_VERB.as_str(),
            SourceSpan::new(offset, offset + 7),
            "unknown verb",
        );
        let file = ForeignDiagnostics {
            path: PathBuf::from("/tmp/actus-bug-0175/other.act"),
            source: other.to_owned(),
            diagnostics: vec![error.clone()],
        };

        let (uri, published) = foreign_diagnostics(&file, &OpenSources::default());

        assert_eq!(uri, "file:///tmp/actus-bug-0175/other.act");
        let range = &published[0].range;
        assert_eq!((range.start.line, range.start.character), (2, 11));
        assert_eq!((range.end.line, range.end.character), (2, 18));
        assert!(published[0].message.contains("at 3:12"), "{}", published[0].message);
        // With the opened file's text the range collapses onto its last line:
        // the defect the placement on the right file prevents.
        let wrong =
            to_lsp_diagnostic(opened, &LineIndex::new(opened), &error, &OpenSources::default())
                .range;
        assert_ne!((wrong.start.line, wrong.start.character), (2, 11));
    }
}
