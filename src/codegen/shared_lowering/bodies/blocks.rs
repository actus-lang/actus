//! The blocks of a body: the actions in their order, and the ways between the blocks.

use std::collections::{BTreeMap, BTreeSet};

use crate::codegen::{
    BackendBlock, BackendBlockId, BackendContractError, BackendInstruction, BackendLayout,
    BackendReturnMode, BackendSignature, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{
    BlockId, Body, LocalId, Operand, Place, Rvalue, Statement, StatementKind, TerminatorKind,
};

use super::super::errors::unsupported;
use super::super::lowered_callees::LoweredCallees;
use super::functions::UnitParts;
use super::homes::{Home, Stored, required_word};
use super::liveness::Liveness;
use super::memory::Address;
use super::objects::DynamicObjects;
use super::storage::{Occupied, occupied_before};
use super::transfers::Made;
use super::writer::{FunctionWriter, Held};

/// A parameter that is lent a word and changes it: the place that the caller lends.
pub(super) struct LentWord {
    pub(super) address: BackendValueId,
    pub(super) ty: BackendValueType,
}

/// A body while its instructions are written.
pub(super) struct BodyLowering<'a> {
    pub(super) body: &'a Body,
    pub(super) writer: FunctionWriter<'a>,
    pub(super) callees: &'a LoweredCallees,
    pub(super) objects: &'a DynamicObjects,
    /// The home of each participant, and the address of those that have a place.
    pub(super) homes: &'a [Home],
    pub(super) addresses: Held,
    pub(super) lent: BTreeMap<LocalId, LentWord>,
    /// The layout of the header that the body returns, when it returns the view of a buffer.
    /// REQ-CG-0021
    returned_header: Option<BackendLayout>,
    liveness: Liveness,
    occupied_before: Vec<BTreeSet<LocalId>>,
    pub(super) occupied: Occupied<'a>,
    /// What the participants hold where control goes on in a block that one way reaches.
    arriving: BTreeMap<BlockId, Held>,
}

impl<'a> BodyLowering<'a> {
    pub(super) fn new(
        body: &'a Body,
        (ends, callees, objects): UnitParts<'a>,
        homes: &'a [Home],
        liveness: Liveness,
    ) -> Self {
        Self {
            body,
            writer: FunctionWriter::new(ends, body.blocks.len() as u32),
            callees,
            objects,
            homes,
            addresses: Held::new(),
            lent: BTreeMap::new(),
            returned_header: None,
            liveness,
            occupied_before: occupied_before(body, homes),
            occupied: Occupied::of(homes, BTreeSet::new()),
            arriving: BTreeMap::new(),
        }
    }

    /// The blocks of the function, the first one of the body first.
    /// REQ-CG-0117
    pub(super) fn blocks(
        mut self,
        signature: &BackendSignature,
    ) -> Result<Vec<BackendBlock>, BackendContractError> {
        if !self.liveness.before[Body::ENTRY.0].is_empty() {
            return Err(unsupported(self.body.span, "internal error: a way to the first block"));
        }
        let gives = &signature.return_value;
        if let (BackendReturnMode::ReturnSlot { layout }, BackendValueType::Pointer) =
            (&gives.passing, gives.ty)
        {
            self.returned_header = Some(*layout);
        }
        self.open(signature)?;
        for block in in_order(self.body) {
            if self.is_continued(block) {
                continue;
            }
            self.enter(block)?;
            self.write(block)?;
        }
        Ok(self.writer.blocks())
    }

    /// Whether `block` only goes on with the actions of the block before it.
    fn is_continued(&self, block: BlockId) -> bool {
        let [before] = self.liveness.before[block.0].as_slice() else { return false };
        let terminator = self.body.block(*before).map(|before| &before.terminator.kind);
        matches!(terminator, Some(TerminatorKind::Goto(_) | TerminatorKind::Call { .. }))
    }

    /// Begins `block`. Where several ways meet, each of them brings the word of every participant
    /// that the block needs.
    /// REQ-CG-0118
    fn enter(&mut self, block: BlockId) -> Result<(), BackendContractError> {
        self.occupied.locals = std::mem::take(&mut self.occupied_before[block.0]);
        if block == Body::ENTRY {
            return Ok(());
        }
        if let Some(held) = self.arriving.remove(&block) {
            self.writer.held = held;
            self.writer.begin(backend_id(block), &[], self.span_of(block));
            return Ok(());
        }
        let needed = self.liveness.needed[block.0].iter().copied().collect::<Vec<_>>();
        let types = needed.iter().map(|local| self.word_of(*local));
        let types = types.collect::<Result<Vec<_>, _>>()?;
        let brought = self.writer.begin(backend_id(block), &types, self.span_of(block));
        self.writer.held = needed.into_iter().zip(brought).collect();
        Ok(())
    }

    /// Writes the actions of `block` and of the blocks that only go on with them.
    fn write(&mut self, mut block: BlockId) -> Result<(), BackendContractError> {
        let body = self.body;
        loop {
            let content = body.block(block);
            let content =
                content.ok_or_else(|| unsupported(body.span, "internal error: no such block"))?;
            for statement in &content.statements {
                self.statement(statement)?;
                self.occupied.statement(statement);
            }
            let span = content.terminator.source.span;
            let next = match &content.terminator.kind {
                TerminatorKind::Goto(next) => *next,
                TerminatorKind::Call { callee, arguments, result, next } => {
                    self.call(callee, arguments, result.as_ref(), span)?;
                    self.occupied.terminator(&content.terminator.kind);
                    *next
                }
                TerminatorKind::SwitchBool { condition, then, otherwise } => {
                    return self.choice(condition, (*then, *otherwise), span);
                }
                TerminatorKind::SwitchTag { subject, arms, otherwise } => {
                    return self.choice_by_variant(subject, (arms, *otherwise), span);
                }
                TerminatorKind::Box { contents, value, result, built, refused } => {
                    let ways = (*built, *refused);
                    return self.boxed((*contents, value), result, ways, span);
                }
                TerminatorKind::Return => return self.returned(span),
            };
            if !self.is_continued(next) {
                return self.go_to(next, span);
            }
            block = next;
        }
    }

    fn statement(&mut self, statement: &Statement) -> Result<(), BackendContractError> {
        let span = statement.source.span;
        match &statement.kind {
            StatementKind::Assign { target, value } => self.assign(target, value, span),
            StatementKind::StorageLive(local) => self.storage_begins(*local, span),
            StatementKind::StorageDead(local) => self.storage_ends(*local, span),
            StatementKind::End(place) => {
                let ended = self.find(place, span)?;
                self.writer.end(ended, span)
            }
            StatementKind::Free(place) => {
                let emptied = self.find(place, span)?;
                self.writer.free(&emptied, span)
            }
        }
    }

    fn assign(
        &mut self,
        target: &Place,
        value: &Rvalue,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let word = match value {
            Rvalue::Use(operand) => return self.transfer(target, operand, span),
            Rvalue::Struct { ty, fields } => return self.structure(target, (*ty, fields), span),
            Rvalue::Variant { ty, variant, slots } => {
                return self.variant(target, (*ty, *variant), slots, span);
            }
            Rvalue::Buffer { length, .. } => {
                let length = self.operand(length, span)?;
                self.writer.new_buffer(length, span)?
            }
            Rvalue::Unary { operator, operand } => self.unary(*operator, operand, span)?,
            Rvalue::Binary { operator, left, right } => {
                self.binary(*operator, (left, right), span)?
            }
            Rvalue::Cast { operand, target } => self.cast(operand, *target, span)?,
        };
        let found = self.find(target, span)?;
        self.writer.put(found, Made::Word(word), span)
    }

    /// The type of the word that the ways between the blocks carry for `local`.
    fn word_of(&self, local: LocalId) -> Result<BackendValueType, BackendContractError> {
        match self.homes[local.0] {
            Home::Block(_) | Home::Arena(_) => Ok(BackendValueType::Pointer),
            home => required_word(home.stored(), self.body.span),
        }
    }

    fn choice(
        &mut self,
        condition: &Operand,
        (then, otherwise): (BlockId, BlockId),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let condition = self.operand(condition, span)?;
        let then = (backend_id(then), self.way(then, span)?);
        let otherwise = (backend_id(otherwise), self.way(otherwise, span)?);
        self.writer.branch(condition, then, otherwise, span);
        Ok(())
    }

    /// Goes on in `next`, a block of the body.
    pub(super) fn go_to(
        &mut self,
        next: BlockId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let brought = self.way(next, span)?;
        self.writer.jump(backend_id(next), brought, span);
        Ok(())
    }

    /// What this way brings to `next`. A block that no other way reaches goes on with what the
    /// participants hold here.
    /// REQ-CG-0118
    pub(super) fn way(
        &mut self,
        next: BlockId,
        span: SourceSpan,
    ) -> Result<Vec<BackendValueId>, BackendContractError> {
        let needed = &self.liveness.needed[next.0];
        if self.liveness.before[next.0].len() == 1 {
            let held = self.writer.held.iter().filter(|(local, _)| needed.contains(local));
            self.arriving.insert(next, held.map(|(local, value)| (*local, *value)).collect());
            return Ok(Vec::new());
        }
        needed.iter().map(|local| self.writer.held_by(*local, span)).collect()
    }

    /// What was lent goes back to its place, and the result to the caller.
    /// REQ-CG-0119
    fn returned(&mut self, span: SourceSpan) -> Result<(), BackendContractError> {
        for (local, LentWord { address, ty }) in &self.lent {
            let (address, ty, value) = (*address, *ty, self.writer.held_by(*local, span)?);
            self.writer.instructions.push(BackendInstruction::ScalarLoanStore {
                address,
                value,
                ty,
                span,
            });
        }
        let value = self.result(span)?;
        self.writer.instructions.push(BackendInstruction::Return { value, span });
        Ok(())
    }

    /// The value that the body returns; `None` when the result lies where the caller takes it.
    /// REQ-CG-0122
    fn result(&mut self, span: SourceSpan) -> Result<Option<BackendValueId>, BackendContractError> {
        let Some(result) = self.body.result() else { return Ok(None) };
        if matches!(self.homes[result.0].stored(), Stored::Nothing | Stored::Bytes(_)) {
            return Ok(None);
        }
        let found = self.home(result, span)?;
        let value = self.writer.word_at(&found, span)?;
        let Some(layout) = self.returned_header else { return Ok(Some(value)) };
        let slot = self.writer.made(BackendValueType::Pointer, |result| {
            BackendInstruction::ReturnSlotAddress { result, span }
        });
        self.writer.copy(Address::of(slot, layout), Address::of(value, layout), span)?;
        Ok(None)
    }

    fn span_of(&self, block: BlockId) -> SourceSpan {
        let content = self.body.block(block);
        content.map_or(self.body.span, |content| {
            let first = content.statements.first().map(|statement| statement.source.span);
            first.unwrap_or(content.terminator.source.span)
        })
    }
}

pub(super) fn backend_id(block: BlockId) -> BackendBlockId {
    BackendBlockId(block.0 as u32)
}

/// The blocks of `body`, each one after every block that all ways to it pass.
fn in_order(body: &Body) -> Vec<BlockId> {
    let successors = |block: BlockId| {
        let content = body.block(block);
        content.map_or_else(Vec::new, |content| content.terminator.kind.successors())
    };
    let mut entered = vec![false; body.blocks.len()];
    entered[Body::ENTRY.0] = true;
    let mut waiting = vec![(Body::ENTRY, successors(Body::ENTRY))];
    let mut left = Vec::new();
    while let Some((block, next)) = waiting.last_mut() {
        match next.pop() {
            Some(next) => {
                if !std::mem::replace(&mut entered[next.0], true) {
                    waiting.push((next, successors(next)));
                }
            }
            None => {
                left.push(*block);
                waiting.pop();
            }
        }
    }
    left.reverse();
    left
}
