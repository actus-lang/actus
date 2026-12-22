use std::path::{Path, PathBuf};

use crate::configuration::ConfigurationFinding;
use crate::diagnostics::Diagnostic;

/// Where a located finding comes from. A front end may present origins
/// differently; the terminal prints a manifest or a module file failure plain
/// and colors a source finding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FindingOrigin {
    /// A diagnostic of a source file's text.
    Source,
    /// A failure of the manifest or the lockfile configuration.
    Manifest,
    /// A failure about a module file, such as a facade naming a missing sibling.
    ModuleFile,
}

/// One reported failure: a [`Diagnostic`] with the file it belongs to. Every
/// failure has a code (ADR-0127). A finding carries no terminal concern.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Finding {
    /// A diagnostic (boxed: it is large) at a place in a file. `source` is
    /// the text of that file, which gives the diagnostic's span its line and
    /// column.
    Located { path: PathBuf, source: String, diagnostic: Box<Diagnostic>, origin: FindingOrigin },
    /// A diagnostic without a place: a finding about a whole file (`path` is
    /// that file) or a toolchain or environment failure (`path` is `None`).
    Unlocated { path: Option<String>, diagnostic: Box<Diagnostic> },
}

impl Finding {
    pub(crate) fn located(
        path: &Path,
        source: impl Into<String>,
        diagnostic: Diagnostic,
        origin: FindingOrigin,
    ) -> Self {
        Self::Located {
            path: path.to_path_buf(),
            source: source.into(),
            diagnostic: Box::new(diagnostic),
            origin,
        }
    }

    pub(crate) fn unlocated(path: Option<&str>, diagnostic: Diagnostic) -> Self {
        Self::Unlocated { path: path.map(str::to_owned), diagnostic: Box::new(diagnostic) }
    }

    /// The code of the finding's diagnostic.
    pub(crate) fn code(&self) -> &str {
        match self {
            Self::Located { diagnostic, .. } | Self::Unlocated { diagnostic, .. } => {
                diagnostic.code()
            }
        }
    }

    /// Whether the finding is a failure of the manifest or the lockfile
    /// (REQ-DIAG-0016).
    pub(crate) fn is_configuration(&self) -> bool {
        let (Self::Located { diagnostic, .. } | Self::Unlocated { diagnostic, .. }) = self;
        diagnostic.phase() == crate::diagnostics::DiagnosticPhase::Configuration
    }

    /// The finding of a configuration failure.
    pub(crate) fn from_configuration(finding: &ConfigurationFinding) -> Self {
        let diagnostic = finding.diagnostic().clone();
        match (finding.manifest(), finding.source()) {
            (Some(manifest), Some(source)) => {
                Self::located(manifest, source, diagnostic, FindingOrigin::Manifest)
            }
            (Some(manifest), None) => {
                Self::unlocated(Some(&manifest.display().to_string()), diagnostic)
            }
            (None, _) => Self::unlocated(None, diagnostic),
        }
    }
}
