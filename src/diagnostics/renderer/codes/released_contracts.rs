//! The code and the message of a release that runs a drop contract, which a contract of the verb
//! does not allow (REQ-EFF-0013). The code is the one of a call with the same fault.

use crate::diagnostics::DiagnosticCode;
use crate::semantic::{EndedValue, ReleaseFault, ReleasesBeyondBudget, SemanticErrorKind};

pub(super) fn code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    let released = match kind {
        SemanticErrorKind::ReleasedContract(released) => released,
        SemanticErrorKind::ReleasesBeyondBudget(_) => {
            return Some(DiagnosticCode::BOUNDED_BUDGET_EXCEEDED);
        }
        _ => return None,
    };
    Some(match released.fault {
        ReleaseFault::UndeclaredEffect(_) => DiagnosticCode::UNDECLARED_EFFECT,
        ReleaseFault::RealtimeEffect(_) => DiagnosticCode::REALTIME_EFFECT,
        ReleaseFault::NondeterministicEffect(_) => DiagnosticCode::NONDETERMINISTIC_CALL,
        ReleaseFault::UndeclaredCapability(_) => DiagnosticCode::UNDECLARED_CAPABILITY,
        ReleaseFault::Unbounded | ReleaseFault::UndeclaredLimit(_) => {
            DiagnosticCode::BOUNDED_BUDGET_EXCEEDED
        }
    })
}

/// The message names the value that ends, the drop contract that its release runs, and what the
/// verb does not allow.
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let released = match kind {
        SemanticErrorKind::ReleasedContract(released) => released,
        SemanticErrorKind::ReleasesBeyondBudget(beyond) => return Some(beyond_budget(beyond)),
        _ => return None,
    };
    let ended = match &released.ended {
        EndedValue::Binding(name) => format!("`{name}`"),
        EndedValue::Temporary => "a value that no binding receives".to_owned(),
        EndedValue::Instance(verb) => format!("a value that {verb} owns"),
    };
    let fault = match &released.fault {
        ReleaseFault::UndeclaredEffect(effect) => {
            format!("which requires undeclared effect `{}`", effect.name())
        }
        ReleaseFault::RealtimeEffect(effect) => {
            format!("which realtime code cannot run with effect `{}`", effect.name())
        }
        ReleaseFault::NondeterministicEffect(effect) => {
            format!("which deterministic code cannot run with effect `{}`", effect.name())
        }
        ReleaseFault::UndeclaredCapability(capability) => {
            format!("which requires undeclared capability `{}`", capability.name())
        }
        ReleaseFault::Unbounded => "which declares no bounded contract".to_owned(),
        ReleaseFault::UndeclaredLimit(limit) => {
            format!("which declares no `{limit}` in its `meta bounded`")
        }
    };
    Some(format!("the end of {ended} runs the drop contract of `{}`, {fault}", released.type_name))
}

fn beyond_budget(beyond: &ReleasesBeyondBudget) -> String {
    let ReleasesBeyondBudget { dimension, limit, required } = beyond;
    match required {
        Some(required) => format!(
            "bounded contract for `{dimension}` allows {limit}, but the body requires {required} \
             with the drop contracts that its releases run"
        ),
        None => format!(
            "bounded contract for `{dimension}` cannot be proven: the releases of the body run drop \
             contracts on an unbounded path"
        ),
    }
}
