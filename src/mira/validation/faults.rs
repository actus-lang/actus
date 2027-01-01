//! What can be wrong with a body, and where.

use std::fmt;

use crate::ast::{HeldType, Role};
use crate::mira::body::{BlockId, Body, LocalId};
use crate::mira::declarations::Declarations;
use crate::mira::ends::Ends;
use crate::mira::place::Place;

/// A rule that a body breaks.
/// REQ-CG-0102
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BodyFault {
    pub site: Site,
    pub kind: BodyFaultKind,
}

/// The part of a body that a fault stands at.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Site {
    Body,
    Local(LocalId),
    Block(BlockId),
    /// The statement of the block that has this place in it.
    Statement(BlockId, usize),
    Terminator(BlockId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BodyFaultKind {
    /// The body has no block to begin in.
    NoBlock,
    /// The body has more than one result.
    SecondResult(LocalId),
    UnknownLocal(LocalId),
    UnknownBlock(BlockId),
    /// No path from the beginning of the body reaches the block.
    Unreachable,
    /// Two arms of a `switch` are for the variant with this place in the enum.
    RepeatedVariant(usize),
    /// The span does not lie in the callable.
    SpanOutside,
    /// The participant is an owner, a view or a loan and has no role, or it is a scalar and has
    /// one other than `ins`.
    LocalRole(Option<Role>),
    /// A value of the type `found` stands where the type `expected` is held.
    TypeDisagrees {
        expected: HeldType,
        found: HeldType,
    },
    /// A value that is no scalar is read as one.
    ReadOfParticipant(HeldType),
    /// A scalar is handed over or observed, though it is a value and takes part in no role.
    ScalarInRole(HeldType),
    /// What the place only observes, or is only lent, is handed over, or what it only observes is
    /// lent.
    NotHeldFor(HeldType),
    /// The argument does not take part as the role of its parameter says.
    ArgumentRole(Option<Role>),
    /// `&&` or `||` stands as an operator, though its second side is evaluated on one path only.
    BranchAsOperator,
    /// The storage of a local that the caller holds begins or ends.
    StorageOfCaller(LocalId),
    /// The storage of the local begins where it is there.
    StorageTwice(LocalId),
    /// The local takes part in an action where it has no storage.
    NoStorage(LocalId),
    /// The local has storage on one path to the block and none on another one.
    StorageDiffers(LocalId),
    /// The local still has storage where the body returns.
    StorageLeft(LocalId),
    /// There is a path on which the local, or the part of it that an action needs, holds no value.
    NoValue(LocalId),
    /// The action needs a payload slot of a variant that nothing has asked the enum for.
    UnknownVariant(LocalId),
    /// The value at the place has an end that acts, and its storage ends or takes another value
    /// before that.
    StillHeld(Place),
    /// What the local owns where a block begins depends on the path that led there.
    HoldingDiffers(LocalId),
}

impl fmt::Display for BodyFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.site {
            Site::Body => write!(formatter, "the body")?,
            Site::Local(local) => write!(formatter, "{local}")?,
            Site::Block(block) => write!(formatter, "{block}")?,
            Site::Statement(block, place) => write!(formatter, "{block}, statement {place}")?,
            Site::Terminator(block) => write!(formatter, "{block}, terminator")?,
        }
        write!(formatter, ": {:?}", self.kind)
    }
}

impl Body {
    /// The rules that the body breaks, in the order of the body; none for a valid one. The rules
    /// about participants are asked only when every local and every block that is named exists.
    /// `types` declares the types that the body names.
    /// REQ-CG-0102
    pub fn faults(&self, types: &Declarations<'_>) -> Vec<BodyFault> {
        let faults = self.graph_faults();
        if !faults.is_empty() {
            return faults;
        }
        let mut faults = self.participant_faults();
        faults.extend(self.storage_faults(&Ends { types, body: self }));
        faults
    }
}
