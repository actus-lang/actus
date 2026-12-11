//! Errors of a declaration `meta intrinsic("<name>")` (ADR-0134).

/// A declaration of an intrinsic verb that cannot be accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IntrinsicDeclarationError {
    /// REQ-TYPE-0045 (`E1167`): the verb is declared outside the standard library.
    OutsideStandardLibrary { verb: String },
}
