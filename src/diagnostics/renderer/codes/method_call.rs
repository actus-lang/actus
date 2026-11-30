use crate::ast::Role;
use crate::semantic::{MethodCallRewrite, SemanticErrorKind};

/// The message of `E1152`: the dot does not call a verb, and the one form that
/// does names the receiver as a participant with its role (REQ-DIAG-0013).
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::MethodCallForm { method, rewrite } = kind else { return None };
    let form = match rewrite {
        Some(MethodCallRewrite { receiver_label, role, .. }) => {
            let role = role.as_ref().map(|role| format!("{} ", role_word(role)));
            format!("{method}({receiver_label}: {}receiver, ...)", role.unwrap_or_default())
        }
        None => format!("{method}(self: ROLE receiver, ...)"),
    };
    Some(format!(
        "`receiver.{method}(...)` does not call a verb: a call names every participant with its role, so write `{form}`"
    ))
}

fn role_word(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}
