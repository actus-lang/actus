//! Errors of the owner `Boxed[T]` and the verb `box` that builds it (ADR-0147).

/// A form of `Boxed[T]` or `box` that cannot be accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BoxedFormError {
    /// REQ-STD-0019 (`E1164`): the argument of `box` is not a struct literal
    /// or an array constructor; `found` says what it is.
    ArgumentNotInPlace { found: String },
    /// REQ-STD-0021 (`E1165`): the type argument of `Boxed` is a view.
    ViewContents { role: crate::ast::Role, contents: String },
    /// REQ-STD-0025 (`E1169`): a drop contract for a box of `contents`.
    DropContract { contents: String },
    /// REQ-STD-0021 (`E1044`): the type holds itself, and a box is on the way.
    HoldsItself { type_name: String },
}
