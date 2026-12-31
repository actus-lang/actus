//! Guard faults: a `case` guard that does more than observe a participant held outside it, or that
//! never answers (ADR-0016, REQ-OWN-0011, REQ-OWN-0126).

/// REQ-OWN-0011 (`E1062`): what a guard does to the participant `name`, which was held before
/// the guard began.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuardFault {
    /// What the guard does to the participant.
    pub action: GuardAction,
    /// The participant, as the program writes it.
    pub name: String,
}

/// REQ-OWN-0126 (`E1062`): a guard with a part that leaves on every path, so that it never answers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SilentGuard {
    /// The part, an `if` or a `case`.
    pub construct: &'static str,
}

/// What a guard does to a participant held outside it instead of observing it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuardAction {
    /// The participant, or a part of it, is handed to another owner: a `dat` or an `erg`
    /// argument, a field or a payload of a value, a new binding, a `return`, the value of a
    /// block.
    HandsOver,
    /// The participant is released with `drop`.
    Releases,
    /// The participant, a field or an element of it is assigned to.
    AssignsTo,
    /// The participant, a field or an element of it is lent with `ins` for a call.
    Lends,
}

impl GuardAction {
    /// The action on `name` as the predicate of a message: ``hands over `p` ``.
    pub fn applied_to(self, name: &str) -> String {
        match self {
            Self::HandsOver => format!("hands over `{name}`"),
            Self::Releases => format!("releases `{name}`"),
            Self::AssignsTo => format!("assigns to `{name}`"),
            Self::Lends => format!("lends `{name}` with `ins`"),
        }
    }
}
