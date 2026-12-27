//! Return faults: a verb that ends or returns against what its signature says of its result
//! (ADR-0152).

/// How a verb ends or returns against its signature.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReturnFault {
    /// REQ-OWN-0097 (`E1028`): a path of a verb that returns a value ends without a `return`.
    MissingValue,
    /// REQ-OWN-0107 (`E1172`): a `return` in a verb that returns nothing.
    InVerbWithoutResult,
    /// REQ-TYPE-0094 (`E1067`): `Err(k)?` in place of `return Err(k);`. The `?` opens a `Result`,
    /// and nothing says what its `Ok` holds.
    ErrorBeforeTry,
}
