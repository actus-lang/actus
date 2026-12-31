use crate::diagnostics::{render_colored_diagnostic, render_unlocated_diagnostic};
use crate::project::check::{Finding, FindingOrigin};

/// The line to print for `finding`. `terminal` says that the stream is a
/// terminal, so a finding that may be colored is. A manifest or a module file
/// failure is always printed plain.
pub(in crate::cli) fn render_finding(finding: &Finding, terminal: bool) -> String {
    match finding {
        Finding::Located { path, source, diagnostic, origin } => {
            let colored = terminal && *origin == FindingOrigin::Source;
            format!(
                "{}: {}",
                path.display(),
                render_colored_diagnostic(source, diagnostic, colored)
            )
        }
        Finding::Unlocated { path: Some(path), diagnostic } => {
            format!("{path}: {}", render_unlocated_diagnostic(diagnostic))
        }
        Finding::Unlocated { path: None, diagnostic } => render_unlocated_diagnostic(diagnostic),
    }
}
