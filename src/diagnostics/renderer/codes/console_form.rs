use crate::semantic::{ConsoleFormRewrite, SemanticErrorKind};

/// The message of `E1154`: the call names a console verb that `std::io` no longer declares, and
/// the message names the console call to write (REQ-STD-0011, REQ-STD-0012). An unlabelled
/// `println` names the labelled form (REQ-STD-0017).
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    if let SemanticErrorKind::UnlabelledConsoleValue { callee, rewrite } = kind {
        // The message names the labelled form to write.
        let label = rewrite.label.unwrap_or("LABEL");
        return Some(format!(
            "`{callee}` names the kind of its value: write `{callee}({label}: x)`"
        ));
    }
    let SemanticErrorKind::ConsoleFormChanged { written, rewrite } = kind else { return None };
    let ConsoleFormRewrite { callee, label, .. } = rewrite;
    let form = match label {
        Some(label) => format!("{callee}({label}: ...)"),
        None if *callee == "flush" => "flush()".to_owned(),
        None => format!("{callee}(LABEL: ...)"),
    };
    Some(format!(
        "`{written}(...)` is replaced by the one console call: write `{form}`; this form is temporary and is retired in 0.4.0"
    ))
}
