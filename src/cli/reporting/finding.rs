use std::path::{Path, PathBuf};

use crate::configuration::ConfigurationFinding;
use crate::diagnostics::{Diagnostic, render_colored_diagnostic, render_unlocated_diagnostic};

/// Whether a located finding may be colored on a terminal. A finding that was
/// always printed plain (a manifest or a module file failure) stays plain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cli) enum ColorPolicy {
    WhenTerminal,
    Never,
}

/// One reported failure: a [`Diagnostic`] with what the terminal needs to
/// print it, or a plain message for a failure that is not a diagnostic yet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli) enum Finding {
    /// A diagnostic (boxed: it is large) at a place in a file. `source` is
    /// the text of that file, which gives the diagnostic's span its line and
    /// column.
    Located { path: PathBuf, source: String, diagnostic: Box<Diagnostic>, color: ColorPolicy },
    /// A diagnostic without a place: a finding about a whole file (`path` is
    /// that file) or a toolchain or environment failure (`path` is `None`).
    Unlocated { path: Option<String>, diagnostic: Box<Diagnostic> },
    /// A failure without a code, printed as `error: <text>`.
    Message(String),
}

impl Finding {
    pub(in crate::cli) fn located(
        path: &Path,
        source: impl Into<String>,
        diagnostic: Diagnostic,
        color: ColorPolicy,
    ) -> Self {
        Self::Located {
            path: path.to_path_buf(),
            source: source.into(),
            diagnostic: Box::new(diagnostic),
            color,
        }
    }

    pub(in crate::cli) fn unlocated(path: Option<&str>, diagnostic: Diagnostic) -> Self {
        Self::Unlocated { path: path.map(str::to_owned), diagnostic: Box::new(diagnostic) }
    }

    pub(in crate::cli) fn message(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }

    /// The finding of a configuration failure, which is always printed plain.
    pub(in crate::cli) fn from_configuration(finding: &ConfigurationFinding) -> Self {
        let diagnostic = finding.diagnostic().clone();
        match (finding.manifest(), finding.source()) {
            (Some(manifest), Some(source)) => {
                Self::located(manifest, source, diagnostic, ColorPolicy::Never)
            }
            (Some(manifest), None) => {
                Self::unlocated(Some(&manifest.display().to_string()), diagnostic)
            }
            (None, _) => Self::unlocated(None, diagnostic),
        }
    }

    /// The line to print. `terminal` says that the stream is a terminal, so a
    /// finding that may be colored is.
    pub(in crate::cli) fn render(&self, terminal: bool) -> String {
        match self {
            Self::Located { path, source, diagnostic, color } => {
                let colored = terminal && *color == ColorPolicy::WhenTerminal;
                format!(
                    "{}: {}",
                    path.display(),
                    render_colored_diagnostic(source, diagnostic, colored)
                )
            }
            Self::Unlocated { path: Some(path), diagnostic } => {
                format!("{path}: {}", render_unlocated_diagnostic(diagnostic))
            }
            Self::Unlocated { path: None, diagnostic } => render_unlocated_diagnostic(diagnostic),
            Self::Message(text) => format!("error: {text}"),
        }
    }
}
