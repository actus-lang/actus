use crate::semantic::{ConsoleFormRewrite, SemanticErrorKind};

/// The message of `E1154`: the console call is written in the form of the one
/// console API, which ends a line only where it says so (REQ-STD-0005,
/// REQ-STD-0006).
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::ConsoleFormChanged { written, rewrite } = kind else { return None };
    let ConsoleFormRewrite { callee, label, .. } = rewrite;
    let name = written.rsplit("::").next().unwrap_or(written);
    let form = match label {
        Some(label) => format!("{callee}({label}: ...)"),
        None => format!("{callee}(...)"),
    };
    Some(if label.is_none() {
        format!(
            "`{name}(...)` ends its line today, and `print` and `eprint` will write exactly the bytes they are given: write `{form}`, which ends the line"
        )
    } else {
        format!(
            "`{written}(...)` is replaced by the one console call: write `{form}`; this form is temporary and is retired in 0.4.0"
        )
    })
}
