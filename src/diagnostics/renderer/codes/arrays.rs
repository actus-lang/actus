//! The messages of an array: its capacity, its index and its elements.

use crate::semantic::{HandedCapacity, LARGEST_CAPACITY, SemanticErrorKind};

pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::InvalidArrayCapacity { capacity } => {
            format!("array capacity `{capacity}` must be a positive compile-time integer")
        }
        SemanticErrorKind::HandedCapacity(fault) => {
            let HandedCapacity { giver, parameter, number } = fault.as_ref();
            let limit = if number.parse() == Ok(0u64) {
                "an element or more".to_owned()
            } else {
                format!("{LARGEST_CAPACITY} elements or fewer")
            };
            format!(
                "{giver} gives an array the capacity `{parameter}`, which is {number} here; an array holds {limit}"
            )
        }
        SemanticErrorKind::InvalidRegionElementType { element } => {
            format!("type `{element}` has no fixed size, which `Region` and `size_of` need")
        }
        SemanticErrorKind::InvalidIndexType { found } => {
            format!("array index must be an integer, found `{found}`")
        }
        SemanticErrorKind::IndexOutOfBounds { index, capacity } => {
            format!("array index `{index}` is outside capacity `{capacity}`")
        }
        SemanticErrorKind::NonIndexableTarget { found } => {
            format!("cannot index value of type `{found}`")
        }
        SemanticErrorKind::IndexedElementTypeMismatch { expected, found } => {
            format!("indexed element type mismatch: expected `{expected}`, found `{found}`")
        }
        _ => return None,
    };
    Some(message)
}
