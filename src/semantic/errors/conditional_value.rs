//! Conditional values that code generation does not lower correctly yet: an
//! `if` or a `case` used as an expression where its branches would not be
//! lowered as branches (ADR-0133, `E1150`).

/// The conditional expression a restriction applies to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConditionalConstruct {
    If,
    Case,
}

impl ConditionalConstruct {
    /// The keyword the user wrote.
    pub fn keyword(self) -> &'static str {
        match self {
            Self::If => "if",
            Self::Case => "case",
        }
    }
}

/// Why the conditional is rejected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConditionalValueCause {
    /// A branch of an `if` value writes a scalar binding declared outside it.
    BranchWrite { binding: String },
    /// The conditional stands inside a branch of another conditional value,
    /// whose branches are lowered statement by statement.
    NestedInBranch,
}

/// The change that lets code generation lower a rejected form, which removes
/// the restriction (ADR-0133).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConditionalLift {
    /// Code generation merges the bindings that the branches of an `if` value
    /// write (bug #146, stage 3).
    BranchMerging,
    /// Code generation lowers the branches of a conditional value as blocks,
    /// so that a conditional value may stand inside one (bug #145, stage 2b).
    BlockBranches,
}

/// A conditional value that is rejected with `E1150`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConditionalValueError {
    pub construct: ConditionalConstruct,
    pub cause: ConditionalValueCause,
    /// The change that will accept the form, or `None` for a form that stays
    /// rejected for good. A temporary restriction says "yet" in its message; a
    /// permanent one does not. Every restriction is temporary today.
    pub lifted_by: Option<ConditionalLift>,
}
