//! The messages of an array: its capacity, its index and its elements.

use crate::semantic::SemanticErrorKind;

pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::InvalidArrayCapacity { capacity } => {
            format!("array capacity `{capacity}` must be a positive compile-time integer")
        }
        SemanticErrorKind::EmptyArray(empty) => {
            let crate::semantic::EmptyArray { giver, capacity } = empty.as_ref();
            format!(
                "{giver} gives an array the capacity `{capacity}`, which is 0 here; an array holds an element or more"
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
