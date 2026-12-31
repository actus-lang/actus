use serde_json::{Value, json};

use crate::diagnostics::{DiagnosticPlace, diagnostic_json};

use super::finding::Finding;
use super::request::CheckOutcome;

/// The version of the `check` document. A field may be added without a new
/// version; one is never removed or renamed without it (ADR-0127).
const SCHEMA_VERSION: u32 = 1;

impl CheckOutcome {
    /// The `check` document: the findings in the order they were reported,
    /// which is the order the terminal prints them.
    pub(crate) fn document(&self) -> Value {
        json!({
            "schema_version": SCHEMA_VERSION,
            "command": "check",
            "input": self.input,
            "strict": self.strict,
            "success": self.success(),
            "diagnostics": self.findings.iter().map(finding_json).collect::<Vec<_>>(),
        })
    }
}

/// The diagnostic object of one finding. The file is the one the terminal
/// prints in front of the finding; a finding without a place has no span.
fn finding_json(finding: &Finding) -> Value {
    match finding {
        Finding::Located { path, source, diagnostic, .. } => {
            let diagnostic =
                diagnostic.as_ref().clone().with_source_path(path.display().to_string());
            diagnostic_json(&diagnostic, DiagnosticPlace::InSource(source))
        }
        Finding::Unlocated { path: Some(path), diagnostic } => {
            let diagnostic = diagnostic.as_ref().clone().with_source_path(path.clone());
            diagnostic_json(&diagnostic, DiagnosticPlace::WholeFile)
        }
        Finding::Unlocated { path: None, diagnostic } => {
            diagnostic_json(diagnostic, DiagnosticPlace::WholeFile)
        }
    }
}
