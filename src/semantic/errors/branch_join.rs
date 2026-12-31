//! The words of a branch-join error (E1061): the construct whose paths
//! disagree and the state a binding is in on each path. Also the faults of an
//! owner that the arms of a conditional end on some paths only (ADR-0153).

use super::SemanticErrorKind;
use crate::semantic::model::ReleasePlace;
use crate::semantic::state::{AccessState, OwnershipState};

/// A fault of an owner that a conditional hands over on one path and releases
/// on another (ADR-0153).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BranchReleaseFault {
    /// REQ-OWN-0116 (`E1173`): a use of the owner `name` after the conditional
    /// `construct`, whose arms ended it in different ways, so no path holds it.
    UseAfter { name: String, construct: Conditional },
    /// REQ-OWN-0113 (`E1061`): the arms of `construct` end the owner `name` on
    /// some paths only, and the `drop` that the short form means in an arm that
    /// still holds it, where `place` says, is rejected for `reason`.
    Rejected {
        name: String,
        construct: Conditional,
        place: ReleasePlace,
        reason: Box<SemanticErrorKind>,
    },
}

/// A conditional whose arms are joined: the only constructs that hand an owner
/// over on one path and release it on another (ADR-0153).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Conditional {
    /// The arms of a `case`.
    Case,
    /// The branches of an `if`.
    If,
}

impl Conditional {
    /// The conditional as a message names it once it lies behind: `` an `if` ``.
    pub fn named(self) -> &'static str {
        match self {
            Self::Case => "a `case`",
            Self::If => "an `if`",
        }
    }
}

impl From<Conditional> for BranchConstruct {
    fn from(conditional: Conditional) -> Self {
        match conditional {
            Conditional::Case => Self::Case,
            Conditional::If => Self::If,
        }
    }
}

/// An `abs` binding of an `if` or `case` value with a branch that makes a fresh owner and
/// another that yields a view: the binding would hold an owner to release on one path and
/// nothing on the other (E1061, ADR-0146 [B8], BUG-0207).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeldBranchMismatch {
    /// The binding, as the program writes it.
    pub name: String,
    /// The conditional whose branches disagree.
    pub construct: BranchConstruct,
}

/// The construct whose paths leave a binding in different states.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BranchConstruct {
    /// The arms of a `case`.
    Case,
    /// The branches of an `if`.
    If,
    /// The `break` and normal exits of a loop.
    Loop,
    /// The entry of a loop and the end of one of its iterations, both of
    /// which lead to the start of an iteration and to the code after the
    /// loop (REQ-OWN-0050, BUG-0246).
    LoopIteration,
    /// The right operand of `&&` or `||`, which runs on one path only.
    ShortCircuit,
}

impl BranchConstruct {
    /// The paths of the construct, as the subject of the message.
    pub fn paths(self) -> &'static str {
        match self {
            Self::Case => "the branches of this `case`",
            Self::If => "the branches of this `if`",
            Self::Loop => "the paths that leave this loop",
            Self::LoopIteration => "the entry and the iterations of this loop",
            Self::ShortCircuit => "the paths through this `&&` or `||`",
        }
    }
}

/// The ownership of a binding in words: `still owned`, `moved`, `dropped`
/// or `partly moved`.
pub fn describe_ownership(ownership: &OwnershipState) -> &'static str {
    match ownership {
        OwnershipState::Active => "still owned",
        OwnershipState::PartiallyMoved { .. } => "partly moved",
        OwnershipState::Moved => "moved",
        OwnershipState::Dropped => "dropped",
    }
}

/// The ownership and access of a binding in words, such as `still owned`
/// or `still owned and frozen by a view`.
pub fn describe_branch_state(ownership: &OwnershipState, access: &AccessState) -> String {
    let ownership = describe_ownership(ownership);
    match access {
        AccessState::Mutable => ownership.to_owned(),
        AccessState::Frozen { .. } => format!("{ownership} and frozen by a view"),
        AccessState::Suspended { .. } => format!("{ownership} and lent out"),
    }
}
