//! The code and the message of an owner that a conditional hands over on one
//! path and releases on another (ADR-0153).

use crate::diagnostics::DiagnosticCode;
use crate::semantic::{BranchConstruct, BranchReleaseFault, SemanticErrorKind};

/// REQ-OWN-0113, REQ-OWN-0116: `E1061` for a release that the short form means and that is
/// rejected, `E1173` for a use after the conditional.
pub(super) fn code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    let SemanticErrorKind::BranchRelease(fault) = kind else { return None };
    Some(match fault {
        BranchReleaseFault::UseAfter { .. } => DiagnosticCode::USE_AFTER_BRANCH_RELEASE,
        BranchReleaseFault::Rejected { .. } => DiagnosticCode::BRANCH_STATE_MISMATCH,
    })
}

/// REQ-OWN-0113, REQ-OWN-0116: the message names the owner and the conditional, and for a
/// rejected release says where the `drop` that the short form means stands and gives the
/// reason that it is rejected there.
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let SemanticErrorKind::BranchRelease(fault) = kind else { return None };
    Some(match fault {
        BranchReleaseFault::UseAfter { name, construct } => format!(
            "use of `{name}` after {} that handed it over on one path and released it on \
             another: no path holds `{name}` here",
            construct.named()
        ),
        BranchReleaseFault::Rejected { name, construct, place, reason } => format!(
            "{} leave `{name}` in different states: handed over or released on one path, still \
             held on another, where `drop({name});` {} is rejected: {}; \
             write `drop({name});` on that path where it is allowed",
            BranchConstruct::from(*construct).paths(),
            if place.is_before_value() {
                "before the value of the path"
            } else {
                "at the end of the path"
            },
            super::semantic_message(reason)
        ),
    })
}
