//! The ownership history of a binding as JSON (ADR-0128), for the semantic
//! model of the language server. Each event carries the state after it, the
//! range of its cause and the cause as data.

use serde_json::{Map, Value, json};

use super::model::{access_name, ownership_name, source_range};
use super::position::LineIndex;
use crate::semantic::{OwnershipCause, OwnershipEvent, OwnershipEventKind};

/// The events of one binding, in the order the analysis recorded them.
/// REQ-OWN-0082: each event carries its kind, the state after it, its range and its cause.
pub(super) fn events_json(
    source: &str,
    index: &LineIndex,
    events: &[OwnershipEvent],
) -> Vec<Value> {
    events
        .iter()
        .map(|event| {
            json!({
                "kind": kind_name(event.kind),
                "ownership": ownership_name(&event.ownership_after),
                "access": access_name(&event.access_after),
                "range": source_range(source, index, event.span),
                "cause": cause_json(&event.cause),
            })
        })
        .collect()
}

const fn kind_name(kind: OwnershipEventKind) -> &'static str {
    match kind {
        OwnershipEventKind::Moved => "moved",
        OwnershipEventKind::Dropped => "dropped",
        OwnershipEventKind::Reinitialized => "reinitialized",
        OwnershipEventKind::Frozen => "frozen",
        OwnershipEventKind::Released => "released",
        OwnershipEventKind::Loaned => "loaned",
        OwnershipEventKind::Returned => "returned",
        OwnershipEventKind::Restored => "restored",
        OwnershipEventKind::Joined => "joined",
    }
}

fn cause_json(cause: &OwnershipCause) -> Value {
    let mut object = Map::new();
    object.insert("kind".to_owned(), json!(cause_kind(cause)));
    for (key, value) in cause_details(cause) {
        object.insert(key.to_owned(), value);
    }
    Value::Object(object)
}

const fn cause_kind(cause: &OwnershipCause) -> &'static str {
    match cause {
        OwnershipCause::DatArgument { .. } => "datArgument",
        OwnershipCause::ErgArgument { .. } => "ergArgument",
        OwnershipCause::Binding => "binding",
        OwnershipCause::Assignment => "assignment",
        OwnershipCause::ElementAssignment => "elementAssignment",
        OwnershipCause::FieldAssignment { .. } => "fieldAssignment",
        OwnershipCause::CaseSubject => "caseSubject",
        OwnershipCause::Try => "try",
        OwnershipCause::Return => "return",
        OwnershipCause::BlockValue => "blockValue",
        OwnershipCause::FieldInitializer { .. } => "fieldInitializer",
        OwnershipCause::Payload => "payload",
        OwnershipCause::ExplicitDrop => "explicitDrop",
        OwnershipCause::Replacement => "replacement",
        OwnershipCause::View { .. } => "view",
        OwnershipCause::ViewEnded { .. } => "viewEnded",
        OwnershipCause::ViewRefrozen { .. } => "viewRefrozen",
        OwnershipCause::Loan { .. } => "loan",
        OwnershipCause::LoanEnded { .. } => "loanEnded",
        OwnershipCause::FieldLoansEnded => "fieldLoansEnded",
        OwnershipCause::BranchStart(_) => "branchStart",
        OwnershipCause::BranchJoin(_) => "branchJoin",
        OwnershipCause::Guard => "guard",
    }
}

fn cause_details(cause: &OwnershipCause) -> Vec<(&'static str, Value)> {
    match cause {
        OwnershipCause::DatArgument { callee, parameter }
        | OwnershipCause::ErgArgument { callee, parameter } => {
            vec![("callee", json!(callee)), ("parameter", json!(parameter))]
        }
        OwnershipCause::Loan { callee, parameter, loan_id } => vec![
            ("callee", json!(callee)),
            ("parameter", json!(parameter)),
            ("loanId", json!(loan_id)),
        ],
        OwnershipCause::FieldAssignment { field } => vec![("field", json!(field))],
        OwnershipCause::FieldInitializer { struct_name, field } => {
            vec![("struct", json!(struct_name)), ("field", json!(field))]
        }
        OwnershipCause::View { borrow_id, holder } => {
            vec![("borrowId", json!(borrow_id)), ("holder", json!(holder))]
        }
        OwnershipCause::ViewEnded { borrow_id } | OwnershipCause::ViewRefrozen { borrow_id } => {
            vec![("borrowId", json!(borrow_id))]
        }
        OwnershipCause::LoanEnded { loan_id } => vec![("loanId", json!(loan_id))],
        OwnershipCause::BranchStart(construct) | OwnershipCause::BranchJoin(construct) => {
            vec![("construct", json!(construct_name(*construct)))]
        }
        _ => Vec::new(),
    }
}

fn construct_name(construct: crate::semantic::BranchConstruct) -> &'static str {
    use crate::semantic::BranchConstruct;
    match construct {
        BranchConstruct::Case => "case",
        BranchConstruct::If => "if",
        BranchConstruct::Loop => "loop",
        BranchConstruct::LoopIteration => "loopIteration",
        BranchConstruct::ShortCircuit => "shortCircuit",
    }
}
