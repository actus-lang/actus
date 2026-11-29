mod codes;
mod json;
mod module;
mod render;
mod suggested_fixes;
mod token_names;

#[cfg(test)]
mod tests;

use super::model::{Diagnostic, DiagnosticPhase, DiagnosticSeverity};

pub use json::{DiagnosticPlace, diagnostic_json, render_json_diagnostics};
pub use module::module_diagnostic;
pub(crate) use render::line_column;
pub use render::{
    lex_diagnostic, parse_diagnostic, render_colored_diagnostic, render_diagnostic,
    render_lex_error, render_parse_error, render_semantic_error, render_unlocated_diagnostic,
    render_unlocated_semantic_error, semantic_diagnostic,
};
pub(crate) use suggested_fixes::{parse_error_fixes, semantic_error_fixes};
