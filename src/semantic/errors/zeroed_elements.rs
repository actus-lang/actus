//! Elements that an array constructor cannot zero (`E1166`).

/// An array constructor whose zeroed elements, of the type `element`, hold a view, which would
/// observe nothing (REQ-VIEW-0108).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZeroedElementsError {
    /// The generic verb that makes the array, as the call spells it, and its type parameter that
    /// the call gives `element` for; `None` where the array is made.
    pub array: Option<(String, String)>,
    pub element: String,
}
