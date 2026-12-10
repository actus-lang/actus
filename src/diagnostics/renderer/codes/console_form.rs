use crate::semantic::{ConsoleFormRewrite, SemanticErrorKind};

/// REQ-STD-0017: the message of `E1021` for an unlabelled console call. The message names the
/// labelled call to write, with the label of the analysed type of the value. A `String` or a
/// `Buffer` is a participant the call observes, so the call writes `abs` for it (REQ-OWN-0090).
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::UnlabelledConsoleValue { callee, rewrite } = kind else { return None };
    let ConsoleFormRewrite { callee: written, label, .. } = rewrite;
    let value = if matches!(label, Some("string" | "buffer")) { "abs x" } else { "x" };
    let label = label.unwrap_or("LABEL");
    Some(format!("`{callee}` names the kind of its value: write `{written}({label}: {value})`"))
}
