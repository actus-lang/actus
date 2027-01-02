//! Where the value of a participant lies.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DeclarationId, HeldType, Holding, Program, TopLevelDecl, TypeId, TypeName};
use crate::codegen::{
    BackendContractError, BackendLayout, BackendLayoutProvider, BackendValueId, BackendValueType,
    LARGE_AGGREGATE_THRESHOLD,
};
use crate::lexer::SourceSpan;
use crate::mira::{
    Body, Declarations, Local, LocalId, LocalKind, Operand, Part, Place, Rvalue, Statement,
    StatementKind, TerminatorKind,
};
use crate::semantic::{Analysis, Callee, LanguageAction};

use super::super::errors::unsupported;
use super::super::scalar_types::backend_value_type;

/// How a participant, or a slot of the value of one, holds what it is declared to hold.
/// REQ-CG-0118, REQ-CG-0121
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stored {
    /// A value without bytes, of the type `Void` (REQ-CG-0057).
    Nothing,
    /// The value is one word. The view of a value of one word is the word, which nothing changes
    /// while it is observed.
    Word(BackendValueType),
    /// The value lies there with all its bytes.
    Bytes(BackendLayout),
    /// The address of the place whose value is observed or lent.
    View(Viewed),
    /// The view of a buffer in a slot, which is its header. The word of it is the address of the
    /// slot.
    /// REQ-CG-0021
    Header(BackendLayout),
}

/// The value at the address that a view is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Viewed {
    /// A word that is lent.
    Word(BackendValueType, BackendLayout),
    Bytes(BackendLayout),
    /// A buffer that is lent: the address of what the runtime keeps for it. A new buffer changes
    /// what is kept there.
    Buffer,
}

/// Where a participant has its value for the whole body.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Home {
    Nothing,
    /// The participant is a word: its value, or the address of what it observes or is lent.
    Word(Stored, Holding),
    /// The value lies at one address from the first action to the last.
    Place(Stored, BackendLayout),
    /// A large value lies in a block of its own, which is there while the participant has its
    /// storage.
    Block(BackendLayout),
    /// A value that only placements in an arena give lies there.
    /// REQ-CG-0124
    Arena(BackendLayout),
}

/// The types of a unit, as its layouts know them.
pub(super) struct UnitTypes<'a> {
    pub(super) layouts: &'a dyn BackendLayoutProvider,
    pub(super) declarations: Declarations<'a>,
    /// The name that the unit has for each type that it declares or takes from another unit. The
    /// layouts are kept by these names.
    names: BTreeMap<DeclarationId, &'a str>,
}

impl<'a> UnitTypes<'a> {
    pub(super) fn of(analysis: &'a Analysis, layouts: &'a dyn BackendLayoutProvider) -> Self {
        let declarations = Declarations::of(analysis);
        Self { layouts, declarations, names: names(&analysis.program) }
    }

    /// The type `held` as the unit names it.
    pub(super) fn named(&self, held: HeldType, span: SourceSpan) -> TypeName {
        let mut name = held.type_name(span);
        self.name(&mut name);
        name
    }

    fn name(&self, type_name: &mut TypeName) {
        if let Some(name) = type_name.resolved.and_then(|identity| self.names.get(&identity)) {
            type_name.name = (*name).to_owned();
        }
        type_name.arguments.iter_mut().for_each(|argument| self.name(argument));
    }

    /// How a participant or a slot that is declared `held` holds its value.
    /// REQ-CG-0118, REQ-CG-0121
    pub(super) fn stored(
        &self,
        held: HeldType,
        span: SourceSpan,
    ) -> Result<Stored, BackendContractError> {
        let name = self.named(held.owned(), span);
        if name.holds_nothing() {
            return Ok(Stored::Nothing);
        }
        let ty = backend_value_type(self.layouts, &name)
            .ok_or_else(|| unsupported(span, "internal error: a type without a layout"))?;
        let bytes = match ty {
            BackendValueType::Aggregate { layout } => Some(layout),
            BackendValueType::Enum { layout } => Some(layout.layout),
            _ => None,
        };
        Ok(match (bytes, held.holding) {
            (Some(layout), Holding::Owned) => Stored::Bytes(layout),
            (Some(layout), _) => Stored::View(Viewed::Bytes(layout)),
            (None, Holding::Lent) if name.name == "Buffer" => Stored::View(Viewed::Buffer),
            (None, Holding::Lent) if name.name != "Arena" => {
                Stored::View(Viewed::Word(ty, self.layout(held.owned(), span)?))
            }
            (None, _) => Stored::Word(ty),
        })
    }

    /// The type of the word that a value of the type `ty` is.
    /// REQ-CG-0118
    pub(super) fn word(
        &self,
        ty: TypeId,
        span: SourceSpan,
    ) -> Result<BackendValueType, BackendContractError> {
        required_word(self.stored(HeldType { ty, holding: Holding::Owned }, span)?, span)
    }

    /// How a slot that is declared `held` holds its value. The view of a buffer is three words
    /// there.
    /// REQ-CG-0021, REQ-CG-0118
    pub(super) fn stored_in_slot(
        &self,
        held: HeldType,
        span: SourceSpan,
    ) -> Result<Stored, BackendContractError> {
        if held.holding != Holding::Owned && held.language_name() == Some("Buffer") {
            return self.header(span).map(Stored::Header);
        }
        self.stored(held, span)
    }

    /// The layout of a slot that holds `held`.
    pub(super) fn layout(
        &self,
        held: HeldType,
        span: SourceSpan,
    ) -> Result<BackendLayout, BackendContractError> {
        let name = self.named(held, span);
        if name.holds_nothing() {
            return Ok(BackendLayout::EMPTY);
        }
        let layout = self.layouts.element_layout_for(&name);
        layout.ok_or_else(|| unsupported(span, "internal error: a type without a layout"))
    }
}

impl UnitTypes<'_> {
    /// Whether `part` is a field of a pack, which lies in the bits of it.
    pub(super) fn is_pack_field(&self, owner: HeldType, part: &Part, span: SourceSpan) -> bool {
        let Part::Field { name } = part else { return false };
        self.layouts.packed_field_for(&self.named(owner.owned(), span), name).is_some()
    }

    /// How many elements an array of the type `held`, or an array field of a pack, has.
    /// REQ-CG-0004
    pub(super) fn capacity(
        &self,
        held: HeldType,
        span: SourceSpan,
    ) -> Result<u32, BackendContractError> {
        let array = self.named(held.owned(), span);
        let capacity = array.arguments.get(1).and_then(|capacity| capacity.name.parse().ok());
        capacity.ok_or_else(|| unsupported(span, "internal error: an array without a capacity"))
    }
}

fn names(program: &Program) -> BTreeMap<DeclarationId, &str> {
    let names = program.declarations.iter().filter_map(|declaration| {
        let (identity, name) = match declaration {
            TopLevelDecl::Struct(value) => (value.identity, &value.name),
            TopLevelDecl::Enum(value) => (value.identity, &value.name),
            TopLevelDecl::Pack(value) => (value.identity, &value.name),
            _ => return None,
        };
        Some((identity?, name.as_str()))
    });
    names.collect()
}

/// The home of each participant of `body`.
/// REQ-CG-0013, REQ-CG-0118
pub(super) fn homes(body: &Body, types: &UnitTypes<'_>) -> Result<Vec<Home>, BackendContractError> {
    let lent = participants_with_a_lent_part(body);
    let placed = placed_participants(body);
    let homes = body.locals.iter().enumerate().map(|(place, local)| {
        // The address of the record of the object.
        if local.kind.is_dynamic() {
            return Ok(Home::Word(Stored::Word(BackendValueType::Pointer), Holding::Observed));
        }
        let stored = types.stored(local.held(), local.span)?;
        Ok(match stored {
            Stored::Nothing => Home::Nothing,
            // The caller lends the place of the value, which is there for the whole body.
            Stored::View(Viewed::Bytes(layout)) if is_parameter(local) => {
                Home::Place(Stored::Bytes(layout), layout)
            }
            Stored::View(Viewed::Word(ty, layout)) if is_parameter(local) => {
                match lent.contains(&LocalId(place)) {
                    true => Home::Place(Stored::Word(ty), layout),
                    false => Home::Word(Stored::Word(ty), Holding::Owned),
                }
            }
            Stored::Bytes(layout) if placed.contains(&LocalId(place)) => Home::Arena(layout),
            Stored::Bytes(layout)
                if layout.size >= LARGE_AGGREGATE_THRESHOLD && !local.kind.is_of_the_caller() =>
            {
                Home::Block(layout)
            }
            Stored::Bytes(layout) => Home::Place(stored, layout),
            Stored::Word(_) if lent.contains(&LocalId(place)) => {
                Home::Place(stored, types.layout(local.held(), local.span)?)
            }
            Stored::Word(_) | Stored::View(_) | Stored::Header(_) => {
                Home::Word(stored, local.held().holding)
            }
        })
    });
    homes.collect()
}

pub(super) fn is_parameter(local: &Local) -> bool {
    matches!(local.kind, LocalKind::Parameter { .. })
}

/// The participants whose own storage another one is lent, or a part of it: a word among them needs
/// a place in memory. What a box holds lies in the block of the box.
fn participants_with_a_lent_part(body: &Body) -> BTreeSet<LocalId> {
    let in_storage =
        |place: &&Place| !place.path.iter().any(|projection| projection.part == Part::Contents);
    let mut lent = BTreeSet::new();
    for block in &body.blocks {
        for Statement { kind, .. } in &block.statements {
            let StatementKind::Assign { target, value } = kind else { continue };
            if let Rvalue::Use(Operand::Lent(place)) = value {
                lent.extend(Some(place).filter(in_storage).map(|place| place.local));
            }
            let part = Some(target).filter(|target| !target.path.is_empty());
            lent.extend(part.filter(in_storage).map(|place| place.local));
        }
        // A call changes the place that it is lent, or the part that it gives a value.
        let changed = match &block.terminator.kind {
            TerminatorKind::Call { arguments, result, .. } => {
                let arguments = arguments.iter().filter_map(|argument| match &argument.operand {
                    Operand::Lent(place) => Some(place),
                    _ => None,
                });
                let result = result.iter().filter(|result| !result.path.is_empty());
                arguments.chain(result).collect()
            }
            TerminatorKind::Box { result, .. } if !result.path.is_empty() => vec![result],
            _ => Vec::new(),
        };
        lent.extend(changed.into_iter().filter(in_storage).map(|place| place.local));
    }
    lent
}

/// The participants of the body that get every whole value from a placement in an arena.
/// REQ-CG-0124
fn placed_participants(body: &Body) -> BTreeSet<LocalId> {
    let (mut placed, mut made) = (BTreeSet::new(), BTreeSet::new());
    for block in &body.blocks {
        for Statement { kind, .. } in &block.statements {
            if let StatementKind::Assign { target, .. } = kind {
                made.extend(target.path.is_empty().then_some(target.local));
            }
        }
        let (givers, result) = match &block.terminator.kind {
            TerminatorKind::Call { callee, result: Some(result), .. } => {
                let is_placed = *callee == Callee::Language(LanguageAction::Place);
                (if is_placed { &mut placed } else { &mut made }, result)
            }
            TerminatorKind::Box { result, .. } => (&mut made, result),
            _ => continue,
        };
        givers.extend(result.path.is_empty().then_some(result.local));
    }
    let of_the_body =
        |local: &LocalId| body.local(*local).is_some_and(|local| !local.kind.is_of_the_caller());
    placed.difference(&made).copied().filter(of_the_body).collect()
}

/// Where new values of a function get their numbers.
pub(in crate::codegen::shared_lowering) trait NewValues {
    fn allocate_value(&mut self, ty: BackendValueType) -> BackendValueId;
    fn type_of(&self, value: BackendValueId) -> Option<BackendValueType>;
}

/// The values of one function, by the place of their number.
#[derive(Default)]
pub(super) struct Values {
    types: Vec<BackendValueType>,
}

impl Values {
    pub(super) fn allocate(&mut self, ty: BackendValueType) -> BackendValueId {
        self.types.push(ty);
        BackendValueId((self.types.len() - 1) as u32)
    }

    pub(super) fn ty(&self, value: BackendValueId) -> BackendValueType {
        self.types[value.0 as usize]
    }
}

impl NewValues for Values {
    fn allocate_value(&mut self, ty: BackendValueType) -> BackendValueId {
        self.allocate(ty)
    }

    fn type_of(&self, value: BackendValueId) -> Option<BackendValueType> {
        Some(self.ty(value))
    }
}

impl Home {
    /// How the participant holds its value.
    pub(super) fn stored(self) -> Stored {
        match self {
            Self::Nothing => Stored::Nothing,
            Self::Word(stored, _) | Self::Place(stored, _) => stored,
            Self::Block(layout) | Self::Arena(layout) => Stored::Bytes(layout),
        }
    }

    /// Whether the word of the participant, its value or the address of it, changes from one
    /// action to another one, so that the ways between the blocks carry it.
    /// REQ-CG-0118
    pub(super) fn is_carried(self) -> bool {
        matches!(self, Self::Word(..) | Self::Block(_) | Self::Arena(_))
    }
}

impl Stored {
    /// The type of the word that a participant with the home [`Home::Word`] is.
    pub(super) fn word(self) -> Option<BackendValueType> {
        match self {
            Self::Word(ty) => Some(ty),
            Self::View(_) | Self::Header(_) => Some(BackendValueType::Pointer),
            Self::Nothing | Self::Bytes(_) => None,
        }
    }
}

/// The type of the word that `stored` is.
pub(super) fn required_word(
    stored: Stored,
    span: SourceSpan,
) -> Result<BackendValueType, BackendContractError> {
    stored.word().ok_or_else(|| unsupported(span, "internal error: a value that is no word"))
}
