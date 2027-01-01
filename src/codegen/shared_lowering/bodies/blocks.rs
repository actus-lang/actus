//! The blocks of a body: the actions in their order, and the ways between the blocks.

use std::collections::BTreeMap;

use crate::codegen::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendInstruction, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{
    BlockId, Body, LocalId, Operand, Place, Rvalue, Statement, StatementKind, TerminatorKind,
};

use super::super::errors::unsupported;
use super::super::lowered_callees::LoweredCallees;
use super::functions::not_lowered;
use super::homes::{UnitTypes, Values};
use super::liveness::Liveness;

/// The value that each participant holds, of those whose value is one word.
type Held = BTreeMap<LocalId, BackendValueId>;

/// A parameter that is lent a word: the place that the caller lends, and what is in it.
pub(super) struct LentWord {
    pub(super) address: BackendValueId,
    pub(super) ty: BackendValueType,
    /// Whether what the body makes of it goes back. An observed word stays as it is.
    pub(super) goes_back: bool,
}

/// A body while its instructions are written.
pub(super) struct BodyLowering<'a> {
    pub(super) body: &'a Body,
    pub(super) types: &'a UnitTypes<'a>,
    pub(super) callees: &'a LoweredCallees,
    pub(super) values: Values,
    /// The parameters that hold their word from the beginning.
    pub(super) given: Held,
    pub(super) lent: BTreeMap<LocalId, LentWord>,
    pub(super) liveness: Liveness,
    /// What the participants hold where control is.
    pub(super) held: Held,
    /// What the participants hold where control goes on in a block that one way reaches.
    pub(super) arriving: BTreeMap<BlockId, Held>,
    /// The instructions of the block that is written.
    pub(super) instructions: Vec<BackendInstruction>,
}

impl BodyLowering<'_> {
    /// The blocks of the function, the first one of the body first.
    /// REQ-CG-0117
    pub(super) fn blocks(mut self) -> Result<Vec<BackendBlock>, BackendContractError> {
        if !self.liveness.before[Body::ENTRY.0].is_empty() {
            return Err(unsupported(self.body.span, "internal error: a way to the first block"));
        }
        let mut blocks = Vec::new();
        for block in in_order(self.body) {
            if self.is_continued(block) {
                continue;
            }
            let parameters = self.enter(block)?;
            self.write(block)?;
            let instructions = std::mem::take(&mut self.instructions);
            blocks.push(BackendBlock { id: backend_id(block), parameters, instructions });
        }
        Ok(blocks)
    }

    /// Whether `block` only goes on with the actions of the block before it.
    fn is_continued(&self, block: BlockId) -> bool {
        let [before] = self.liveness.before[block.0].as_slice() else { return false };
        let terminator = self.body.block(*before).map(|before| &before.terminator.kind);
        matches!(terminator, Some(TerminatorKind::Goto(_) | TerminatorKind::Call { .. }))
    }

    /// Begins `block`. Where several ways meet, each of them brings the value of every participant
    /// that the block needs.
    /// REQ-CG-0118
    fn enter(
        &mut self,
        block: BlockId,
    ) -> Result<Vec<BackendBlockParameter>, BackendContractError> {
        if block == Body::ENTRY {
            self.held = std::mem::take(&mut self.given);
            for (local, LentWord { address, ty, .. }) in &self.lent {
                let (address, ty, span) = (*address, *ty, self.body.span);
                let result = self.values.allocate(ty);
                self.instructions.push(BackendInstruction::ScalarLoanLoad {
                    result,
                    address,
                    ty,
                    span,
                });
                self.held.insert(*local, result);
            }
            return Ok(Vec::new());
        }
        if let Some(held) = self.arriving.remove(&block) {
            self.held = held;
            return Ok(Vec::new());
        }
        let needed = self.liveness.needed[block.0].clone();
        self.held = Held::new();
        let mut parameters = Vec::new();
        for local in needed {
            let span = self.span_of(block);
            let ty = self.word_of(local, span)?;
            let value = self.values.allocate(ty);
            self.held.insert(local, value);
            parameters.push(BackendBlockParameter { value, ty, span });
        }
        Ok(parameters)
    }

    /// Writes the actions of `block` and of the blocks that only go on with them.
    fn write(&mut self, mut block: BlockId) -> Result<(), BackendContractError> {
        let body = self.body;
        loop {
            let content = body.block(block);
            let content =
                content.ok_or_else(|| unsupported(body.span, "internal error: no such block"))?;
            content.statements.iter().try_for_each(|statement| self.statement(statement))?;
            let span = content.terminator.source.span;
            let next = match &content.terminator.kind {
                TerminatorKind::Goto(next) => *next,
                TerminatorKind::Call { callee, arguments, result, next } => {
                    self.call(callee, arguments, result.as_ref(), span)?;
                    *next
                }
                TerminatorKind::SwitchBool { condition, then, otherwise } => {
                    return self.choice(condition, (*then, *otherwise), span);
                }
                TerminatorKind::SwitchTag { .. } => {
                    return Err(not_lowered(span, "a choice by the variant of an enum"));
                }
                TerminatorKind::Return => return self.returned(span),
            };
            if !self.is_continued(next) {
                let (target, arguments) = (backend_id(next), self.way(next, span)?);
                self.instructions.push(BackendInstruction::Jump { target, arguments, span });
                return Ok(());
            }
            block = next;
        }
    }

    fn statement(&mut self, statement: &Statement) -> Result<(), BackendContractError> {
        let span = statement.source.span;
        match &statement.kind {
            StatementKind::Assign { target, value } => {
                let made = self.value(value, span)?;
                self.put(target, made, span)
            }
            // A word lies in no storage.
            StatementKind::StorageLive(local) | StatementKind::StorageDead(local) => {
                self.word_of(*local, span).map(|_| ())
            }
            StatementKind::End(_) | StatementKind::Free(_) => {
                Err(not_lowered(span, "the end of an owner"))
            }
        }
    }

    fn value(
        &mut self,
        value: &Rvalue,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        match value {
            Rvalue::Use(operand) => self.operand(operand, span),
            Rvalue::Unary { operator, operand } => self.unary(*operator, operand, span),
            Rvalue::Binary { operator, left, right } => self.binary(*operator, (left, right), span),
            Rvalue::Cast { operand, target } => self.cast(operand, *target, span),
            Rvalue::Struct { .. } | Rvalue::Variant { .. } | Rvalue::Buffer { .. } => {
                Err(not_lowered(span, "a value of several parts"))
            }
        }
    }

    /// The value that `operand` is for an action.
    pub(super) fn operand(
        &mut self,
        operand: &Operand,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        match operand {
            Operand::Constant(constant) => self.constant(constant, span),
            Operand::Read(place)
            | Operand::HandedOver(place)
            | Operand::Observed(place)
            | Operand::Lent(place) => {
                self.require_whole(place, span)?;
                self.held_by(place.local, span)
            }
        }
    }

    /// `place` holds `value` from now on.
    pub(super) fn put(
        &mut self,
        place: &Place,
        value: BackendValueId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        self.require_whole(place, span)?;
        if self.values.ty(value) != self.word_of(place.local, span)? {
            return Err(unsupported(span, "internal error: a value of another type"));
        }
        self.held.insert(place.local, value);
        Ok(())
    }

    fn require_whole(&self, place: &Place, span: SourceSpan) -> Result<(), BackendContractError> {
        if place.path.is_empty() { Ok(()) } else { Err(not_lowered(span, "a part of a value")) }
    }

    fn held_by(
        &self,
        local: LocalId,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        self.word_of(local, span)?;
        let held = self.held.get(&local).copied();
        held.ok_or_else(|| unsupported(span, "internal error: a participant without a value"))
    }

    /// The instruction that makes a value of the type `ty`.
    pub(super) fn made(
        &mut self,
        ty: BackendValueType,
        instruction: impl FnOnce(BackendValueId) -> BackendInstruction,
    ) -> BackendValueId {
        let result = self.values.allocate(ty);
        self.instructions.push(instruction(result));
        result
    }

    fn choice(
        &mut self,
        condition: &Operand,
        (then, otherwise): (BlockId, BlockId),
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let condition = self.operand(condition, span)?;
        let then_arguments = self.way(then, span)?;
        let else_arguments = self.way(otherwise, span)?;
        self.instructions.push(BackendInstruction::Branch {
            condition,
            then_block: backend_id(then),
            else_block: backend_id(otherwise),
            then_arguments,
            else_arguments,
            span,
        });
        Ok(())
    }

    /// What this way brings to `next`. A block that no other way reaches goes on with what the
    /// participants hold here.
    /// REQ-CG-0118
    fn way(
        &mut self,
        next: BlockId,
        span: SourceSpan,
    ) -> Result<Vec<BackendEdgeArgument>, BackendContractError> {
        let needed = &self.liveness.needed[next.0];
        if self.liveness.before[next.0].len() == 1 {
            let held = self.held.iter().filter(|(local, _)| needed.contains(local));
            self.arriving.insert(next, held.map(|(local, value)| (*local, *value)).collect());
            return Ok(Vec::new());
        }
        let brought = needed.iter().map(|local| {
            let value = self.held_by(*local, span)?;
            Ok(BackendEdgeArgument { value, ty: self.values.ty(value), span })
        });
        brought.collect()
    }

    /// What was lent goes back to its place, and the result to the caller.
    /// REQ-CG-0119
    fn returned(&mut self, span: SourceSpan) -> Result<(), BackendContractError> {
        for (local, LentWord { address, ty, goes_back }) in &self.lent {
            if *goes_back {
                let (address, ty, value) = (*address, *ty, self.held_by(*local, span)?);
                self.instructions.push(BackendInstruction::ScalarLoanStore {
                    address,
                    value,
                    ty,
                    span,
                });
            }
        }
        let value = self.body.result().map(|result| self.held_by(result, span)).transpose()?;
        self.instructions.push(BackendInstruction::Return { value, span });
        Ok(())
    }

    fn span_of(&self, block: BlockId) -> SourceSpan {
        let content = self.body.block(block);
        content.map_or(self.body.span, |content| {
            let first = content.statements.first().map(|statement| statement.source.span);
            first.unwrap_or(content.terminator.source.span)
        })
    }
}

fn backend_id(block: BlockId) -> BackendBlockId {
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
