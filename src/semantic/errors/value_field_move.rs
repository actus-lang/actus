//! A move-only value read by value out of a value field (ADR-0046 2.1, `E1010`).

/// REQ-OWN-0084, REQ-DIAG-0023: the value field whose value would leave its struct on its own, as
/// the message names it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValueFieldMove {
    /// The path that is read, such as `x.q`.
    pub path: String,
    /// The struct that declares the field, such as `P`.
    pub owner_type: String,
    /// The field, such as `q`.
    pub field: String,
    /// The declared type of the field, such as `I`.
    pub field_type: String,
}
