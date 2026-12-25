//! A fresh owner written where an `abs` field, payload or element only observes (ADR-0046, `E1160`).

/// REQ-VIEW-0098: the `abs` field, payload or element, and the value that makes a fresh owner there that
/// no participant would own.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FreshViewOwner {
    /// The holder as the message names it, such as the `abs` field `b` of `Held`.
    pub holder: String,
    /// The value that makes the owner, such as the call to `make`.
    pub value: String,
}
