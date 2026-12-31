//! Analyzes the package of an opened document.
//!
//! The document is analyzed the way `actus check <file>` analyzes it, through
//! one compilation session whose files are the open documents, and the result
//! serves the diagnostics and the semantic queries of the document alike
//! (BUG-0181). A document outside a package is not analyzed here.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::ast::Program;
use crate::project::check::OpenSources;
use crate::project::check::{
    DocumentPackage, FileFacts, ProjectFacts, analyze_document_package, collect_files,
    document_file_facts,
};
use crate::semantic::SemanticFacts;
use crate::session::canonical_path;
use crate::target::TargetSpec;

use crate::lsp::editor::declaration_index::DeclarationIndex;
use crate::lsp::editor::uri::file_uri_to_path;

/// The analysis of the package of one document, with what is needed to place
/// a failure on the file that holds it and to read the facts of the document.
pub(in crate::lsp) struct PackageAnalysis {
    pub(in crate::lsp::editor) package: DocumentPackage,
    pub(in crate::lsp::editor) opened: PathBuf,
    target: TargetSpec,
    /// The facts of every file of the package, collected on first use.
    files: OnceLock<Option<ProjectFacts>>,
    /// The declarations of the package by identity, built on first use.
    declarations: OnceLock<Option<DeclarationIndex>>,
}

impl PackageAnalysis {
    /// The semantic facts of the document, with spans in its own text, or the
    /// reason there are none: the first failure the package check reports
    /// (REQ-DIAG-0015).
    pub(in crate::lsp) fn document_facts(&self) -> Result<SemanticFacts, String> {
        match &self.package.outcome {
            Ok(plan) => {
                Ok(document_file_facts(plan, &self.package.session, &self.target, &self.opened))
            }
            Err(findings) => Err(findings
                .first()
                .map_or_else(|| "the package does not check".to_owned(), failure_reason)),
        }
    }
}

impl PackageAnalysis {
    /// Whether the package checks: only then does the analysis have facts.
    pub(in crate::lsp) fn checks(&self) -> bool {
        self.package.outcome.is_ok()
    }

    /// The facts of every file of the package, each with its own text and
    /// file-local spans (BUG-0184), or `None` when the package does not check.
    pub(in crate::lsp) fn package_files(&self) -> Option<&[FileFacts]> {
        self.files
            .get_or_init(|| {
                let plan = self.package.outcome.as_ref().ok()?;
                Some(collect_files(plan, &self.package.session, &self.target))
            })
            .as_ref()
            .map(|facts| facts.files.as_slice())
    }

    /// The declarations of the package by identity and the places that use them, or
    /// `None` when the package does not check (REQ-DIAG-0018).
    pub(in crate::lsp) fn declarations(&self) -> Option<&DeclarationIndex> {
        self.declarations
            .get_or_init(|| {
                let plan = self.package.outcome.as_ref().ok()?;
                Some(DeclarationIndex::build(plan, &self.package.session))
            })
            .as_ref()
    }

    /// The facts of the opened document alone, as [`Self::package_files`]
    /// holds them.
    pub(in crate::lsp) fn opened_file_facts(&self) -> Option<&FileFacts> {
        self.package_files()?.iter().find(|file| same_file(&file.path, &self.opened))
    }
}

/// Whether two paths name one file.
pub(in crate::lsp::editor) fn same_file(first: &Path, second: &Path) -> bool {
    first == second || canonical_path(first) == canonical_path(second)
}

/// The code and the message of a finding, as a reason a query is unavailable.
fn failure_reason(finding: &crate::project::check::Finding) -> String {
    let diagnostic = match finding {
        crate::project::check::Finding::Located { diagnostic, .. }
        | crate::project::check::Finding::Unlocated { diagnostic, .. } => diagnostic,
    };
    format!("the package does not check: {} {}", diagnostic.code(), diagnostic.message())
}

/// Analyzes the package of the document `uri`, whose parsed form is `program`,
/// with `overlays` as the text of the open files. `None` when the document is
/// not part of a package.
pub(in crate::lsp) fn analyze_package(
    uri: &str,
    program: &Program,
    overlays: &OpenSources,
    target: &TargetSpec,
) -> Option<PackageAnalysis> {
    let opened = file_uri_to_path(uri)?;
    let package = analyze_document_package(&opened, program, overlays, target)?;
    Some(PackageAnalysis {
        package,
        opened,
        target: target.clone(),
        files: OnceLock::new(),
        declarations: OnceLock::new(),
    })
}

pub(super) fn path_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_owned))
        .collect()
}
