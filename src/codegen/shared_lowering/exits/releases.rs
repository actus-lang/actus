//! How each owner that an exit releases is released: the bridge calls and their places.

use crate::codegen::model::LoweredCleanupInstruction;
use crate::codegen::{BackendCleanupResolvedDescriptor, BackendLayout};
use crate::lexer::SourceSpan;

/// A test of the variant tag an enum carries at `offset` in a value of the
/// layout `owner`: the step runs only when the tag of `size` bytes equals
/// `discriminant`, which selects the variant that owns the payload.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CleanupGuard {
    pub(crate) owner: BackendLayout,
    pub(crate) offset: u32,
    pub(crate) size: u8,
    pub(crate) discriminant: u32,
}

/// One part of the way from the owner's value to the part that a step
/// releases. `owner` is the layout of the value the offset is relative to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CleanupHop {
    /// The variant test that must hold for the rest of the way.
    Variant(CleanupGuard),
    /// The block of the box whose pointer, of the layout `pointer`, is at
    /// `offset`; the rest of the way is relative to the block (REQ-STD-0018).
    Block { owner: BackendLayout, offset: u32, pointer: BackendLayout },
}

/// One step of a release, addressed relative to the owner's value, or to the
/// last block on its `path`, with the variant tests on the path that must all
/// hold for it to run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CleanupStep {
    pub(crate) release: StepRelease,
    pub(crate) path: Vec<CleanupHop>,
}

/// What a step of a release does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StepRelease {
    /// Calls a bridge.
    Bridge(BackendCleanupResolvedDescriptor),
    /// Releases each of the `count` elements of an array that starts at
    /// `offset`, the last one first, by `steps` relative to the element.
    Elements { offset: u32, count: u32, element: BackendLayout, steps: Vec<CleanupStep> },
}

/// A call of `box` (REQ-STD-0019): the type it builds in a block and, for the
/// path without a block, the release of each owner handed over for a part of
/// the value, by the span of the expression that gave it (REQ-STD-0022).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BoxConstruction {
    pub(crate) contents: crate::ast::TypeName,
    pub(crate) owners: Vec<(SourceSpan, PlaceRelease)>,
}

/// The release of one owner: the binding by its index (and the name it is
/// declared with, under which the lowering holds its current value), the
/// action the instructions record, and the bridge calls in their order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct OwnerRelease {
    pub(crate) binding_index: usize,
    pub(crate) name: String,
    pub(crate) action: LoweredCleanupInstruction,
    pub(crate) steps: Vec<CleanupStep>,
}

/// The release of the value a field or an array element held, run by the
/// assignment that replaces it (ADR-0125). For a field, the steps address the
/// field from the value the lowering holds for the field's owner (`c` in
/// `c.b = ...`); for an element, from the element the lowering loads before
/// it stores the new one. `action` names the binding the place lies in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlaceRelease {
    pub(crate) action: LoweredCleanupInstruction,
    pub(crate) steps: Vec<CleanupStep>,
}

/// The owners one scope releases, in reverse declaration order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ScopeRelease {
    pub(crate) span: SourceSpan,
    pub(crate) owners: Vec<OwnerRelease>,
    /// The arenas the scope releases after its owners (ADR-0030, ADR-0125).
    pub(crate) arenas: Vec<ArenaRelease>,
}

/// The release of an arena owner: its placements end in one bulk step that
/// empties the arena, by setting the offset word of `width` bytes that
/// follows its `capacity` bytes of storage back to zero.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ArenaRelease {
    pub(crate) name: String,
    pub(crate) capacity: u32,
    pub(crate) width: u32,
}
