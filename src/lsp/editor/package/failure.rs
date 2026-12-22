//! Places the failure of a package analysis on the file it belongs to.
//!
//! Analyzing the module of an opened file loads the modules it imports, so a
//! failure can be found in another file. The failure is localized through the
//! compilation session's source map, the same way `actus check` finds the path
//! it prints, so its span is turned into a range with the text of the file
//! that holds it and never with the text of the opened document (BUG-0175).
//! The opened file gets one error at the import declaration through which the
//! failing module is reached.

use std::path::{Path, PathBuf};

use crate::ast::{Program, TopLevelDecl};
use crate::diagnostics::{Diagnostic, DiagnosticRelatedLocation, line_column};
use crate::lexer::SourceSpan;
use crate::project::check::Finding;
use crate::session::CompilationSession;
use crate::session::canonical_path;

use super::analysis::path_components;

/// The diagnostics of one file other than the opened document, with the text
/// their spans point into.
pub(in crate::lsp::editor) struct ForeignDiagnostics {
    pub(in crate::lsp::editor) path: PathBuf,
    pub(in crate::lsp::editor) source: String,
    pub(in crate::lsp::editor) diagnostics: Vec<Diagnostic>,
}

/// A failure placed on files: `own` is in the opened document (its spans are
/// in the document's text), `foreign` is in the files it was found in.
pub(in crate::lsp::editor) struct PlacedFailure {
    pub(in crate::lsp::editor) own: Vec<Diagnostic>,
    pub(in crate::lsp::editor) foreign: Vec<ForeignDiagnostics>,
}

/// What the placement of a failure needs to know about the analysis.
pub(in crate::lsp::editor) struct FailureContext<'a> {
    pub(in crate::lsp::editor) session: &'a CompilationSession,
    pub(in crate::lsp::editor) opened: &'a Path,
    /// The opened document, parsed alone (its spans are in its own text).
    pub(in crate::lsp::editor) program: &'a Program,
    pub(in crate::lsp::editor) project_root: &'a Path,
    /// The roots whose directories are modules: the package, the runtime and
    /// the dependencies.
    pub(in crate::lsp::editor) module_roots: &'a [PathBuf],
}

/// Places the findings `actus check` reports for the package on the files
/// that hold them. A finding in the opened file is an own diagnostic. A finding
/// in another file is a foreign diagnostic of that file, and the opened file
/// gets the import-site diagnostic that points at it. The findings are the
/// ones the check gives, with the fixes it computes from the programs of the
/// plan (BUG-0181, REQ-DIAG-0014).
pub(in crate::lsp::editor) fn place_findings(
    findings: &[Finding],
    context: &FailureContext<'_>,
) -> PlacedFailure {
    let mut placed = PlacedFailure { own: Vec::new(), foreign: Vec::new() };
    for finding in findings {
        let PlacedFailure { own, foreign } = place_finding(finding.clone(), context);
        placed.own.extend(own);
        for file in foreign {
            match placed.foreign.iter_mut().find(|known| known.path == file.path) {
                Some(known) => known.diagnostics.extend(file.diagnostics),
                None => placed.foreign.push(file),
            }
        }
    }
    placed
}

fn finding_path(finding: &Finding, opened: &Path) -> PathBuf {
    let path = match finding {
        Finding::Located { path, .. } => path.clone(),
        Finding::Unlocated { path, .. } => {
            path.as_deref().map_or_else(|| opened.to_owned(), PathBuf::from)
        }
    };
    if same_file(&path, opened) { opened.to_owned() } else { path }
}

fn place_finding(finding: Finding, context: &FailureContext<'_>) -> PlacedFailure {
    let path = finding_path(&finding, context.opened);
    if finding.is_configuration() && path != context.opened {
        return place_configuration_failure(finding, path);
    }
    let (source, diagnostic) = match finding {
        Finding::Located { source, diagnostic, .. } => (source, *diagnostic),
        Finding::Unlocated { diagnostic, .. } => {
            let text = context.session.source_map().lock().source_of(&path).map(str::to_owned);
            (text.unwrap_or_default(), *diagnostic)
        }
    };
    if path == context.opened {
        return PlacedFailure { own: vec![diagnostic], foreign: Vec::new() };
    }
    let site = import_site_diagnostic(&path, &source, &diagnostic, context);
    PlacedFailure {
        own: vec![site],
        foreign: vec![ForeignDiagnostics { path, source, diagnostics: vec![diagnostic] }],
    }
}

/// A failure of the manifest or the lockfile belongs to that file alone: the
/// opened document gets no diagnostic for it, because every error it would show
/// follows from the dependencies that did not load (REQ-DIAG-0016).
fn place_configuration_failure(finding: Finding, path: PathBuf) -> PlacedFailure {
    let (source, diagnostic) = match finding {
        Finding::Located { source, diagnostic, .. } => (source, *diagnostic),
        Finding::Unlocated { diagnostic, .. } => {
            (std::fs::read_to_string(&path).unwrap_or_default(), *diagnostic)
        }
    };
    PlacedFailure {
        own: Vec::new(),
        foreign: vec![ForeignDiagnostics { path, source, diagnostics: vec![diagnostic] }],
    }
}

/// The error at the import declaration of the opened file through which the
/// module of `failing` is reached, or at the start of the file when no
/// declaration reaches it. It has the code of the failure it reports.
fn import_site_diagnostic(
    failing: &Path,
    source: &str,
    failure: &Diagnostic,
    context: &FailureContext<'_>,
) -> Diagnostic {
    let modules = modules_of(failing, context.module_roots);
    let name = modules.first().cloned().unwrap_or_else(|| file_stem(failing));
    let (line, column) = line_column(source, failure.span().start);
    let relative = relative_path(failing, context.project_root);
    let message = format!(
        "error in imported module `{name}`: {} ({relative}:{line}:{column})",
        failure.message()
    );
    let span = import_site_span(context.program, context.opened, failing, &modules)
        .unwrap_or_else(|| SourceSpan::new(0, 0));
    Diagnostic::error(failure.code(), span, message)
        .with_source_path(context.opened.display().to_string())
        .with_related_location(DiagnosticRelatedLocation::new(
            Some(failing.display().to_string()),
            failure.span(),
            failure.message(),
        ))
}

/// The span of the import declaration that reaches one of `modules` (the
/// innermost exact module first, then a parent or a child of one), or of the `open` declaration
/// of the facade that names the failing sibling file.
fn import_site_span(
    program: &Program,
    opened: &Path,
    failing: &Path,
    modules: &[String],
) -> Option<SourceSpan> {
    let imports = || {
        program.declarations.iter().filter_map(|declaration| match declaration {
            TopLevelDecl::Import(import) => Some(import),
            _ => None,
        })
    };
    let exact = modules.iter().find_map(|module| imports().find(|import| import.path == *module));
    let related = || imports().find(|import| modules.iter().any(|m| nests(&import.path, m)));
    if let Some(import) = exact.or_else(related) {
        return Some(import.span);
    }
    let stem = file_stem(failing);
    let siblings = opened.parent().zip(failing.parent()).is_some_and(|(a, b)| a == b);
    program.declarations.iter().find_map(|declaration| match declaration {
        TopLevelDecl::OpenSibling(open) if siblings && open.name == stem => Some(open.span),
        _ => None,
    })
}

/// Whether one of two module paths is the other followed by `::` and more.
fn nests(import: &str, module: &str) -> bool {
    import.starts_with(&format!("{module}::")) || module.starts_with(&format!("{import}::"))
}

/// The modules whose directory holds `file`, the innermost first.
fn modules_of(file: &Path, roots: &[PathBuf]) -> Vec<String> {
    let Some(root) = roots.iter().find(|root| file.starts_with(root)) else {
        return Vec::new();
    };
    let mut modules = Vec::new();
    let mut directory = file.parent();
    while let Some(current) = directory.filter(|path| path.starts_with(root) && path != root) {
        let facade = current.file_name().and_then(|name| name.to_str()).map(|n| format!("{n}.act"));
        if let (Some(facade), Ok(module)) = (facade, current.strip_prefix(root))
            && current.join(facade).is_file()
        {
            modules.push(path_components(module).join("::"));
        }
        directory = current.parent();
    }
    modules
}

fn file_stem(path: &Path) -> String {
    path.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned())
}

/// `path` relative to the project, written with `/` like the command line
/// prints it.
fn relative_path(path: &Path, project_root: &Path) -> String {
    let relative = path.strip_prefix(project_root).unwrap_or(path);
    relative.to_string_lossy().replace('\\', "/")
}

fn same_file(first: &Path, second: &Path) -> bool {
    first == second || canonical_path(first) == canonical_path(second)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::import_site_span;
    use crate::lexer::{SourceSpan, scan};
    use crate::parser::parse;

    fn program(source: &str) -> crate::ast::Program {
        parse(scan(source).0).expect("test source parses")
    }

    /// BUG-0175
    #[test]
    fn the_innermost_module_is_reached_by_the_import_that_names_it() {
        let source = "import {\n    t,\n    open t::pipelines,\n};\n";
        let modules = ["t::pipelines".to_owned(), "t".to_owned()];
        let span = import_site_span(
            &program(source),
            Path::new("/p/src/t/transport/f.act"),
            Path::new("/p/src/t/pipelines/p.act"),
            &modules,
        )
        .expect("an import reaches the module");
        assert!(source[span.start..].starts_with("open t::pipelines"), "{span:?}");
    }

    /// BUG-0175
    #[test]
    fn a_facade_is_reached_at_the_open_line_of_the_failing_sibling() {
        let source = "open q;\nopen p;\n";
        let span = import_site_span(
            &program(source),
            Path::new("/p/src/t/pipelines/pipelines.act"),
            Path::new("/p/src/t/pipelines/p.act"),
            &["t::pipelines".to_owned()],
        )
        .expect("the facade opens the sibling");
        assert!(source[span.start..].starts_with("open p;"), "{span:?}");
    }

    /// BUG-0175
    #[test]
    fn no_declaration_reaches_a_module_that_nothing_imports() {
        let span = import_site_span(
            &program("import other;\nopen q;\n"),
            Path::new("/p/src/t/transport/f.act"),
            Path::new("/p/src/t/pipelines/p.act"),
            &["t::pipelines".to_owned()],
        );
        assert_eq!(span, None::<SourceSpan>);
    }
}
