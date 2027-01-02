//! The storage of the participants: places of the frame, places of the caller and blocks of large
//! values.

use std::collections::BTreeSet;

use crate::codegen::signature::pointer_layout;
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendLayout, BackendParameter, BackendReturnMode,
    BackendSignature, BackendValueId, BackendValueType, LARGE_AGGREGATE_THRESHOLD, SymbolIdentity,
};
use crate::lexer::SourceSpan;
use crate::mira::{Body, Local, LocalId, LocalKind, Operand, Place};
use crate::mira::{Statement, StatementKind, TerminatorKind};
use crate::runtime::{AGGREGATE_ALLOCATE_SYMBOL, AGGREGATE_DROP_SYMBOL};

use super::super::errors::unsupported;
use super::blocks::{BodyLowering, LentWord};
use super::homes::{Home, Stored, is_parameter, required_word};
use super::memory::Address;
use super::writer::FunctionWriter;

impl BodyLowering<'_> {
    /// Gives every participant that has one place for the whole body that place, and takes what
    /// the caller hands over.
    /// REQ-CG-0118, REQ-CG-0119, REQ-CG-0121, REQ-CG-0122
    pub(super) fn open(
        &mut self,
        signature: &BackendSignature,
    ) -> Result<(), BackendContractError> {
        let body = self.body;
        // The values that the caller hands over are the first ones of the function.
        let given = signature.parameters.iter().map(|parameter| {
            let is_bytes = matches!(
                parameter.ty,
                BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. }
            );
            let is_address = is_bytes || parameter.passing.lent_word(parameter.ty).is_some();
            let ty = if is_address { BackendValueType::Pointer } else { parameter.ty };
            (self.writer.values.allocate(ty), parameter)
        });
        let mut given = given.collect::<Vec<_>>().into_iter();
        for (place, local) in body.locals.iter().enumerate() {
            let (id, home) = (LocalId(place), self.homes[place]);
            if is_parameter(local) {
                let given = given.next().ok_or_else(|| {
                    unsupported(local.span, "internal error: a parameter without a signature")
                })?;
                self.take_parameter((id, local), home, given)?;
            } else if let Home::Place(_, layout) = home {
                let is_result = local.kind == LocalKind::Result;
                let mode = &signature.return_value.passing;
                let address = match mode {
                    BackendReturnMode::ReturnSlot { .. } if is_result => {
                        let result = self.writer.values.allocate(BackendValueType::Pointer);
                        let span = local.span;
                        self.writer
                            .frame
                            .push(BackendInstruction::ReturnSlotAddress { result, span });
                        result
                    }
                    _ => {
                        let slot = self.writer.frame_slot(layout, local.span);
                        self.writer.pointer(slot, local.span)
                    }
                };
                self.addresses.insert(id, address);
            }
        }
        Ok(())
    }

    /// Takes the participant that the caller hands over for the parameter `local`.
    fn take_parameter(
        &mut self,
        (id, local): (LocalId, &Local),
        home: Home,
        (given, parameter): (BackendValueId, &BackendParameter),
    ) -> Result<(), BackendContractError> {
        let span = local.span;
        let lent = parameter.passing.lent_word(parameter.ty);
        match (home, lent) {
            (Home::Nothing, _) => {}
            (Home::Word(stored, _), None) => {
                if self.writer.values.ty(given) != required_word(stored, span)? {
                    return Err(unsupported(span, "internal error: a parameter of another type"));
                }
                self.writer.held.insert(id, given);
            }
            (Home::Word(..), Some(ty)) => {
                let value = self.writer.made(ty, |result| BackendInstruction::ScalarLoanLoad {
                    result,
                    address: given,
                    ty,
                    span,
                });
                self.writer.held.insert(id, value);
                if parameter.role == crate::ast::Role::Ins {
                    self.lent.insert(id, LentWord { address: given, ty });
                }
            }
            (Home::Place(Stored::Word(_), layout), None) => {
                let slot = self.writer.frame_slot(layout, span);
                self.writer.store(slot, (given, layout), span);
                let address = self.writer.pointer(slot, span);
                self.addresses.insert(id, address);
            }
            (Home::Place(..), _) => {
                self.addresses.insert(id, given);
            }
            (Home::Block(_) | Home::Arena(_), _) => {
                return Err(unsupported(span, "internal error: a parameter in a block"));
            }
        }
        Ok(())
    }

    /// The storage of `local` begins. A large value gets a block for it.
    /// REQ-CG-0026
    pub(super) fn storage_begins(
        &mut self,
        local: LocalId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if let Some(Home::Block(layout)) = self.homes.get(local.0).copied() {
            let block = self.writer.new_storage(layout, span)?;
            self.writer.held.insert(local, block);
        }
        Ok(())
    }

    /// The storage of `local` ends, and with it the block that it holds.
    /// REQ-CG-0029, REQ-CLEAN-0084, REQ-CLEAN-0095
    pub(super) fn storage_ends(
        &mut self,
        local: LocalId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if let Some(Home::Block(layout)) = self.homes.get(local.0).copied() {
            let block = self.writer.held_by(local, span)?;
            self.writer.held.remove(&local);
            self.writer.free_storage(block, layout, span)?;
        }
        Ok(())
    }

    /// The place where a callee with the participants `operands` leaves the result of `layout`
    /// for `target`: the target itself, when it has storage of its own that holds nothing yet and
    /// no participant of the call lies there. Another result gets a place beside it.
    /// REQ-CG-0122
    pub(super) fn place_of_result(
        &mut self,
        target: Option<&Place>,
        operands: &[&Operand],
        layout: BackendLayout,
        span: SourceSpan,
    ) -> Result<ResultPlace, BackendContractError> {
        let held = target.and_then(|target| target.slot(self.body));
        let is_secret = held.is_some_and(|held| self.writer.ends.holds_secret(held));
        let is_free = |target: &&Place| {
            let mut places = operands.iter().filter_map(|operand| operand.place());
            target.path.is_empty()
                && !places.any(|place| place.local == target.local)
                && !self.occupied.locals.contains(&target.local)
        };
        let target = target.filter(is_free);
        let address = match target.and_then(|target| self.homes.get(target.local.0)) {
            Some(Home::Place(Stored::Bytes(_), _)) => {
                target.and_then(|target| self.addresses.get(&target.local))
            }
            Some(Home::Block(_)) => target.and_then(|target| self.writer.held.get(&target.local)),
            _ => None,
        };
        match address {
            Some(address) => Ok(ResultPlace::Target(Address::of(*address, layout))),
            None => self.writer.beside(layout, is_secret, span).map(ResultPlace::Beside),
        }
    }
}

impl FunctionWriter<'_> {
    /// A place for a value between two actions. A large one gets a block, like a participant. The
    /// place of a secret holds only zeroes when nothing needs it any more.
    /// REQ-CG-0121, REQ-CLEAN-0108
    pub(super) fn beside(
        &mut self,
        layout: BackendLayout,
        is_secret: bool,
        span: SourceSpan,
    ) -> Result<Beside, BackendContractError> {
        if layout.size < LARGE_AGGREGATE_THRESHOLD {
            return Ok(Beside { place: self.frame_slot(layout, span), block: None, is_secret });
        }
        let block = self.new_storage(layout, span)?;
        Ok(Beside { place: Address::of(block, layout), block: Some((block, layout)), is_secret })
    }

    /// Nothing needs the place any more.
    pub(super) fn leave(
        &mut self,
        beside: Beside,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if beside.is_secret {
            self.wipe(beside.place, span)?;
        }
        match beside.block {
            Some((block, layout)) => self.free_storage(block, layout, span),
            None => Ok(()),
        }
    }

    /// A block for a value of `layout`.
    fn new_storage(
        &mut self,
        layout: BackendLayout,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let arguments = vec![
            self.storage_number(layout.size, span)?,
            self.storage_number(layout.alignment, span)?,
        ];
        let callee = runtime_symbol(AGGREGATE_ALLOCATE_SYMBOL, span)?;
        Ok(self.made(BackendValueType::Pointer, |result| BackendInstruction::Call {
            callee,
            arguments,
            result: Some(result),
            span,
        }))
    }

    fn free_storage(
        &mut self,
        block: BackendValueId,
        layout: BackendLayout,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let arguments = vec![
            block,
            self.storage_number(layout.size, span)?,
            self.storage_number(layout.alignment, span)?,
        ];
        self.runtime_action(AGGREGATE_DROP_SYMBOL, arguments, span)
    }

    /// Calls the function `symbol` of the runtime, which gives nothing.
    pub(super) fn runtime_action(
        &mut self,
        symbol: &str,
        arguments: Vec<BackendValueId>,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let callee = runtime_symbol(symbol, span)?;
        self.instructions.push(BackendInstruction::Call { callee, arguments, result: None, span });
        Ok(())
    }

    /// A number of bytes, as wide as an address.
    pub(super) fn storage_number(
        &mut self,
        number: u32,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let word = pointer_layout(self.types.layouts)
            .ok_or_else(|| unsupported(span, "internal error: an address without a layout"))?;
        let ty = BackendValueType::Integer { signed: false, width: (word.size * 8) as u8 };
        let value = u64::from(number);
        Ok(self.made(ty, |result| BackendInstruction::Constant { result, ty, value, span }))
    }
}

/// Where a callee leaves a result that is no word.
pub(super) enum ResultPlace {
    Target(Address),
    Beside(Beside),
    /// The place of the header of a view.
    Header(Address),
}

impl ResultPlace {
    pub(super) fn address(&self) -> Address {
        match self {
            Self::Target(address)
            | Self::Header(address)
            | Self::Beside(Beside { place: address, .. }) => *address,
        }
    }
}

/// A place for a value between two actions.
pub(super) struct Beside {
    pub(super) place: Address,
    block: Option<(BackendValueId, BackendLayout)>,
    is_secret: bool,
}

fn runtime_symbol(symbol: &str, span: SourceSpan) -> Result<SymbolIdentity, BackendContractError> {
    SymbolIdentity::external_raw(symbol).map_err(|error| unsupported(span, error.to_string()))
}

/// The participants with bytes in a place or a block that hold a value.
pub(super) struct Occupied<'a> {
    homes: &'a [Home],
    pub(super) locals: BTreeSet<LocalId>,
}

impl<'a> Occupied<'a> {
    pub(super) fn of(homes: &'a [Home], locals: BTreeSet<LocalId>) -> Self {
        Self { homes, locals }
    }

    pub(super) fn statement(&mut self, statement: &Statement) {
        match &statement.kind {
            StatementKind::Assign { target, value } => {
                value.operands().into_iter().for_each(|operand| self.takes(operand));
                self.gives(target);
            }
            StatementKind::StorageLive(local) | StatementKind::StorageDead(local) => {
                self.locals.remove(local);
            }
            StatementKind::End(place) | StatementKind::Free(place) => self.leaves(place),
        }
    }

    /// The parts of a value that got no block are still there.
    /// REQ-STD-0022
    pub(super) fn terminator(&mut self, terminator: &TerminatorKind) {
        match terminator {
            TerminatorKind::Call { arguments, result, .. } => {
                arguments.iter().for_each(|argument| self.takes(&argument.operand));
                result.iter().for_each(|result| self.gives(result));
            }
            TerminatorKind::Box { result, .. } => self.gives(result),
            _ => {}
        }
    }

    fn takes(&mut self, operand: &Operand) {
        if let Operand::HandedOver(place) = operand {
            self.leaves(place);
        }
    }

    fn leaves(&mut self, place: &Place) {
        if place.path.is_empty() {
            self.locals.remove(&place.local);
        }
    }

    fn gives(&mut self, place: &Place) {
        let home = self.homes.get(place.local.0);
        if matches!(home, Some(Home::Place(Stored::Bytes(_), _) | Home::Block(_))) {
            self.locals.insert(place.local);
        }
    }
}

/// The participants that can hold a value where each block begins: a way to the block has given
/// them one and has not taken it.
pub(super) fn occupied_before(body: &Body, homes: &[Home]) -> Vec<BTreeSet<LocalId>> {
    let mut given = Occupied::of(homes, BTreeSet::new());
    for (place, _) in body.locals.iter().enumerate().filter(|(_, local)| is_parameter(local)) {
        given.gives(&Place::whole(LocalId(place)));
    }
    let mut before = vec![None; body.blocks.len()];
    before[Body::ENTRY.0] = Some(given.locals);
    let mut waiting = vec![Body::ENTRY];
    while let Some(block) = waiting.pop() {
        let Some(content) = body.block(block) else { continue };
        let mut occupied = Occupied::of(homes, before[block.0].clone().unwrap_or_default());
        content.statements.iter().for_each(|statement| occupied.statement(statement));
        occupied.terminator(&content.terminator.kind);
        for next in content.terminator.kind.successors() {
            let arrives_more = match &mut before[next.0] {
                Some(known) => {
                    let count = known.len();
                    known.extend(&occupied.locals);
                    known.len() != count
                }
                unknown => {
                    *unknown = Some(occupied.locals.clone());
                    true
                }
            };
            if arrives_more {
                waiting.push(next);
            }
        }
    }
    before.into_iter().map(Option::unwrap_or_default).collect()
}
