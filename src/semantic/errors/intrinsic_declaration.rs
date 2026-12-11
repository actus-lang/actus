//! Errors of a declaration `meta intrinsic("<name>")` (ADR-0134).

use crate::ast::IntrinsicVerb;

/// A declaration of an intrinsic verb that cannot be accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IntrinsicDeclarationError {
    /// REQ-TYPE-0045 (`E1167`): the verb is declared outside the standard library.
    OutsideStandardLibrary { verb: String },
    /// REQ-TYPE-0046 (`E1168`): the declaration does not say what the language performs; `part`
    /// is the part of it that differs.
    SignatureMismatch { intrinsic: IntrinsicVerb, part: &'static str },
}
