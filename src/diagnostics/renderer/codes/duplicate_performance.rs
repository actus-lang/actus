use crate::semantic::{DuplicatePerformance, SemanticErrorKind};

/// The message of `E1156`: the role, the type and where the two performances are (REQ-TYPE-0028).
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::DuplicatePerformance(duplicate) = kind else { return None };
    let DuplicatePerformance { role, target, first_module, second_module, .. } = &**duplicate;
    Some(format!(
        "role `{role}` is performed for `{target}` twice, {}; a type takes part in the action of a role by one performance only",
        places(first_module.as_deref(), second_module.as_deref())
    ))
}

/// Where the two performances are: in the same file, or in which modules.
fn places(first: Option<&str>, second: Option<&str>) -> String {
    match (first, second) {
        (None, None) => "both in this file".to_owned(),
        (Some(first), None) => format!("in module `{first}` and in the program"),
        (None, Some(second)) => format!("in the program and in module `{second}`"),
        (Some(first), Some(second)) if first == second => format!("both in module `{first}`"),
        (Some(first), Some(second)) => format!("in module `{first}` and in module `{second}`"),
    }
}
