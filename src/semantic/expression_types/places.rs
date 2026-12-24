//! The agreement of a value with the type of the place that receives it (REQ-CG-0054).

use crate::ast::{DeclarationIdentity, HeldType, Node, NodeId, Place, Stmt};
use crate::semantic::analyzer::is_integer_type_name;

use super::faults::{Agreement, TypeFaultKind};
use super::table::{BodyTypes, NodeYield};

/// REQ-CG-0054: the faults of the values that the statement `node` hands to a place. A value has
/// the type of the place that receives it: the value of an owner that of the binding, the bounds
/// of a range that of the numbers the loop counts, and an assigned value that of the place it is
/// written to. How the place holds the value is its role and is not compared. The write of a
/// packed field fits an integer to the width of the field (ADR-0042), so an integer that is
/// assigned to a field may be of another integer type.
pub(super) fn place_faults(records: &BodyTypes, node: Node<'_>) -> Vec<(NodeId, TypeFaultKind)> {
    let (place, values) = match node {
        Node::Statement(Stmt::OwnerDecl { initializer, id, .. }) => (*id, vec![initializer]),
        Node::Statement(Stmt::Assignment { target, value, .. }) => (target.id(), vec![value]),
        Node::Statement(Stmt::ForRange { binding, start, end, .. }) => {
            (binding.id, vec![start, end.as_ref()])
        }
        _ => return Vec::new(),
    };
    let Some(NodeYield::Value(place)) = records.recorded(place) else { return Vec::new() };
    let is_field =
        matches!(node, Node::Statement(Stmt::Assignment { target: Place::Field { .. }, .. }));
    let faults = values.into_iter().filter_map(|value| received_fault(records, value.id(), place));
    faults
        .filter(|(_, handed, _)| !(is_field && is_integer(*handed) && is_integer(place)))
        .map(|(value, _, kind)| (value, kind))
        .collect()
}

/// The fault of the value `value` that `place` receives.
fn received_fault(
    records: &BodyTypes,
    value: NodeId,
    place: HeldType,
) -> Option<(NodeId, HeldType, TypeFaultKind)> {
    let NodeYield::Value(handed) = records.recorded(value)? else { return None };
    if handed.ty == place.ty || views_contents(handed, place) {
        return None;
    }
    let required = NodeYield::Value(HeldType { ty: place.ty, holding: handed.holding });
    let kind = TypeFaultKind::Disagreement {
        with: Agreement::Place,
        recorded: NodeYield::Value(handed),
        required: Some(required),
    };
    Some((value, handed, kind))
}

/// REQ-STD-0020: whether `handed` is a box and `place` observes what the box holds.
fn views_contents(handed: HeldType, place: HeldType) -> bool {
    let identity = handed.ty.declaration().identity();
    matches!(identity, DeclarationIdentity::Builtin { name } if name == "Boxed")
        && handed.ty.arguments().iter().any(|held| held.ty == place.ty)
}

/// Whether `held` is an integer of the language.
fn is_integer(held: HeldType) -> bool {
    let identity = held.ty.declaration().identity();
    matches!(identity, DeclarationIdentity::Builtin { name } if is_integer_type_name(name))
}
