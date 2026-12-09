//! The words of a branch-join error (E1061): the construct whose paths
//! disagree and the state a binding is in on each path.

use crate::semantic::state::{AccessState, OwnershipState};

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
