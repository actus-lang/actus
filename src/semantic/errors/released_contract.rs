use crate::ast::{Capability, Effect};

/// REQ-EFF-0013: a release that runs a drop contract, which a contract of the verb does not allow.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleasedContract {
    /// The type whose drop contract runs.
    pub type_name: String,
    pub ended: EndedValue,
    pub fault: ReleaseFault,
}

/// REQ-EFF-0013: a verb whose calls and loops keep its `meta bounded`, but not with the drop
/// contracts that its releases run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleasesBeyondBudget {
    pub dimension: &'static str,
    pub limit: u64,
    /// What the verb needs; `None` when no number of runs is known.
    pub required: Option<u64>,
}

/// The value whose release runs the drop contract.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EndedValue {
    Binding(String),
    /// A value that no binding receives.
    Temporary,
    /// A value of an instance of this generic verb.
    Instance(String),
}

/// What the contract of the verb does not allow.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReleaseFault {
    UndeclaredEffect(Effect),
    RealtimeEffect(Effect),
    NondeterministicEffect(Effect),
    UndeclaredCapability(Capability),
    /// The drop contract has no `meta bounded`, in a verb that has one.
    Unbounded,
    /// The drop contract does not declare this limit of its `meta bounded`, which the verb limits.
    UndeclaredLimit(&'static str),
}
