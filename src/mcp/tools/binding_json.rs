//! A binding in view at a place, as JSON (ADR-0128).
//!
//! The state of a binding is its state at the place asked about, and
//! `changed_by` is the event that put it there; a binding that still has the
//! state of its declaration has none.

use serde_json::{Map, Value, json};

use crate::ast::Role;
use crate::project_check::{BindingReport, StateChange};
use crate::semantic::{AccessState, OwnershipCause, OwnershipEventKind, OwnershipState};

/// The JSON object of one binding.
pub(super) fn binding_json(report: &BindingReport) -> Value {
    let mut binding = json!({
        "name": report.name,
        "role": role_label(&report.role),
        "type": report.type_name,
        "ownership": ownership_label(&report.ownership),
        "access": access_label(&report.access),
        "declared_at": { "line": report.line, "column": report.column },
        "changed_by": report.changed_by.as_ref().map(change_json),
    });
    if let OwnershipState::PartiallyMoved { fields } = &report.ownership {
        binding["moved_fields"] = json!(fields);
    }
    binding
}

/// The lower-case spelling of a role in source.
pub(super) const fn role_label(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}

const fn ownership_label(state: &OwnershipState) -> &'static str {
    match state {
        OwnershipState::Active => "active",
        OwnershipState::PartiallyMoved { .. } => "partially_moved",
        OwnershipState::Moved => "moved",
        OwnershipState::Dropped => "dropped",
    }
}

const fn access_label(state: &AccessState) -> &'static str {
    match state {
        AccessState::Mutable => "mutable",
        AccessState::Frozen { .. } => "frozen",
        AccessState::Suspended { .. } => "suspended",
    }
}

fn change_json(change: &StateChange) -> Value {
    json!({
        "kind": event_label(change.kind),
        "cause": cause_json(&change.cause),
        "line": change.line,
        "column": change.column,
    })
}

const fn event_label(kind: OwnershipEventKind) -> &'static str {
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

/// The cause as an object: `kind` names the construct, and the other
/// properties carry the names it involves.
fn cause_json(cause: &OwnershipCause) -> Value {
    let mut object = Map::new();
    object.insert("kind".to_owned(), json!(cause_label(cause)));
    for (key, value) in cause_details(cause) {
        object.insert(key.to_owned(), value);
    }
    Value::Object(object)
}

const fn cause_label(cause: &OwnershipCause) -> &'static str {
    match cause {
        OwnershipCause::DatArgument { .. } => "dat_argument",
        OwnershipCause::ErgArgument { .. } => "erg_argument",
        OwnershipCause::Binding => "binding",
        OwnershipCause::Assignment => "assignment",
        OwnershipCause::ElementAssignment => "element_assignment",
        OwnershipCause::FieldAssignment { .. } => "field_assignment",
        OwnershipCause::CaseSubject => "case_subject",
        OwnershipCause::Try => "try",
        OwnershipCause::Return => "return",
        OwnershipCause::BlockValue => "block_value",
        OwnershipCause::FieldInitializer { .. } => "field_initializer",
        OwnershipCause::Payload => "payload",
        OwnershipCause::ExplicitDrop => "explicit_drop",
        OwnershipCause::Replacement => "replacement",
        OwnershipCause::View { .. } => "view",
        OwnershipCause::ViewEnded { .. } => "view_ended",
        OwnershipCause::ViewRefrozen { .. } => "view_refrozen",
        OwnershipCause::Loan { .. } => "loan",
        OwnershipCause::LoanEnded { .. } => "loan_ended",
        OwnershipCause::FieldLoansEnded => "field_loans_ended",
        OwnershipCause::BranchStart(_) => "branch_start",
        OwnershipCause::BranchJoin(_) => "branch_join",
        OwnershipCause::Guard => "guard",
    }
}

/// The names and numbers a cause carries, as the properties of its object.
fn cause_details(cause: &OwnershipCause) -> Vec<(&'static str, Value)> {
    match cause {
        OwnershipCause::DatArgument { callee, parameter }
        | OwnershipCause::ErgArgument { callee, parameter } => {
            vec![("callee", json!(callee)), ("parameter", json!(parameter))]
        }
        OwnershipCause::Loan { callee, parameter, loan_id } => vec![
            ("callee", json!(callee)),
            ("parameter", json!(parameter)),
            ("loan_id", json!(loan_id)),
        ],
        OwnershipCause::FieldAssignment { field } => vec![("field", json!(field))],
        OwnershipCause::FieldInitializer { struct_name, field } => {
            vec![("struct", json!(struct_name)), ("field", json!(field))]
        }
        OwnershipCause::View { borrow_id, .. }
        | OwnershipCause::ViewEnded { borrow_id }
        | OwnershipCause::ViewRefrozen { borrow_id } => vec![("borrow_id", json!(borrow_id))],
        OwnershipCause::LoanEnded { loan_id } => vec![("loan_id", json!(loan_id))],
        _ => Vec::new(),
    }
}
