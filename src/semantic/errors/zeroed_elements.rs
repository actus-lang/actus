//! Elements that an array constructor cannot zero (`E1166`).

/// The part of a type that has no zeroed value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ZeroedPart {
    /// REQ-VIEW-0108: a view would observe nothing.
    View,
    /// REQ-STD-0021: a box would be an owner without a block.
    Box,
    /// REQ-OWN-0099: an arena would have no storage.
    Arena,
}

/// An array constructor whose zeroed elements, of the type `element`, hold `part`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZeroedElementsError {
    /// The generic verb that makes the array, as the call spells it, and its type parameter that
    /// the call gives `element` for; `None` where the array is made.
    pub array: Option<(String, String)>,
    pub element: String,
    pub part: ZeroedPart,
}
