//! The blocks of a body: the actions in their order, and the ways between the blocks.

use std::collections::{BTreeMap, BTreeSet};

use crate::codegen::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendInstruction, BackendSignature, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::{
    BlockId, Body, LocalId, Operand, Place, Rvalue, Statement, StatementKind, TerminatorKind,
};

use super::super::errors::unsupported;
use super::super::lowered_callees::LoweredCallees;
use super::functions::not_lowered;
use super::homes::{Home, Stored, UnitTypes, Values, required_word};
use super::liveness::Liveness;
use super::storage::{Occupied, occupied_before};
use super::transfers::Made;

/// The word that each participant holds, of those that are one.
type Held = BTreeMap<LocalId, BackendValueId>;

/// A parameter that is lent a word and changes it: the place that the caller lends.
pub(super) struct LentWord {
    pub(super) address: BackendValueId,
    pub(super) ty: BackendValueType,
}

/// A body while its instructions are written.
pub(super) struct BodyLowering<'a> {
    pub(super) body: &'a Body,
    pub(super) types: &'a UnitTypes<'a>,
    pub(super) callees: &'a LoweredCallees,
    /// The home of each participant, and the address of those that have a place.
    pub(super) homes: &'a [Home],
    pub(super) addresses: Held,
    pub(super) values: Values,
    pub(super) lent: BTreeMap<LocalId, LentWord>,
    liveness: Liveness,
    occupied_before: Vec<BTreeSet<LocalId>>,
    /// What the participants hold where control is.
    pub(super) held: Held,
    pub(super) occupied: Occupied<'a>,
    /// What the participants hold where control goes on in a block that one way reaches.
    arriving: BTreeMap<BlockId, Held>,
    /// The instructions that give the places of the frame their addresses.
    pub(super) frame: Vec<BackendInstruction>,
    /// The block that is written, and its instructions.
    current: (BackendBlockId, Vec<BackendBlockParameter>),
    pub(super) instructions: Vec<BackendInstruction>,
    written: Vec<BackendBlock>,
    /// The number of the next block that no block of the body stands for.
    next_block: u32,
}

impl<'a> BodyLowering<'a> {
    pub(super) fn new(
        (body, types, callees): (&'a Body, &'a UnitTypes<'a>, &'a LoweredCallees),
        homes: &'a [Home],
        liveness: Liveness,
    ) -> Self {
        Self {
            body,
            types,
            callees,
            homes,
            addresses: Held::new(),
            values: Values::default(),
            lent: BTreeMap::new(),
            liveness,
            occupied_before: occupied_before(body, homes),
            held: Held::new(),
            occupied: Occupied::of(homes, BTreeSet::new()),
            arriving: BTreeMap::new(),
            frame: Vec::new(),
            current: (backend_id(Body::ENTRY), Vec::new()),
            instructions: Vec::new(),
            written: Vec::new(),
            next_block: body.blocks.len() as u32,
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
        self.open(signature)?;
        for block in in_order(self.body) {
            if self.is_continued(block) {
                continue;
            }
            self.enter(block)?;
            self.write(block)?;
        }
        self.finish();
        if let Some(first) = self.written.first_mut() {
            first.instructions.splice(0..0, self.frame);
        }
        Ok(self.written)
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
            self.held = held;
            self.begin(backend_id(block), &[], self.span_of(block));
            return Ok(());
        }
        let needed = self.liveness.needed[block.0].iter().copied().collect::<Vec<_>>();
        let types = needed.iter().map(|local| self.word_of(*local));
        let types = types.collect::<Result<Vec<_>, _>>()?;
        let brought = self.begin(backend_id(block), &types, self.span_of(block));
        self.held = needed.into_iter().zip(brought).collect();
        Ok(())
    }

    /// A block that stands for no block of the body.
    pub(super) fn new_block(&mut self) -> BackendBlockId {
        self.next_block += 1;
        BackendBlockId(self.next_block - 1)
    }

    /// Goes on in `block`, to which each way brings values of the types `types`.
    pub(super) fn begin(
        &mut self,
        block: BackendBlockId,
        types: &[BackendValueType],
        span: SourceSpan,
    ) -> Vec<BackendValueId> {
        self.finish();
        let values = types.iter().map(|ty| self.values.allocate(*ty)).collect::<Vec<_>>();
        let parameters = values.iter().zip(types);
        let parameters =
            parameters.map(|(value, ty)| BackendBlockParameter { value: *value, ty: *ty, span });
        self.current = (block, parameters.collect());
        values
    }

    /// The block that is written has all its instructions.
    fn finish(&mut self) {
        let instructions = std::mem::take(&mut self.instructions);
        if !instructions.is_empty() {
            let (id, parameters) = self.current.clone();
            self.written.push(BackendBlock { id, parameters, instructions });
        }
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
                    self.occupied.call(arguments, result.as_ref());
                    *next
                }
                TerminatorKind::SwitchBool { condition, then, otherwise } => {
                    return self.choice(condition, (*then, *otherwise), span);
                }
                TerminatorKind::SwitchTag { subject, arms, otherwise } => {
                    return self.choice_by_variant(subject, (arms, *otherwise), span);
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
            StatementKind::End(_) | StatementKind::Free(_) => {
                Err(not_lowered(span, "the end of an owner"))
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
            Rvalue::Buffer { .. } => return Err(not_lowered(span, "a new buffer")),
            Rvalue::Unary { operator, operand } => self.unary(*operator, operand, span)?,
            Rvalue::Binary { operator, left, right } => {
                self.binary(*operator, (left, right), span)?
            }
            Rvalue::Cast { operand, target } => self.cast(operand, *target, span)?,
        };
        let found = self.find(target, span)?;
        self.put(found, Made::Word(word), span)
    }

    /// The word that the participant `local` holds.
    pub(super) fn held_by(
        &self,
        local: LocalId,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let held = self.held.get(&local).copied();
        held.ok_or_else(|| unsupported(span, "internal error: a participant without a value"))
    }

    /// The type of the word that the ways between the blocks carry for `local`.
    fn word_of(&self, local: LocalId) -> Result<BackendValueType, BackendContractError> {
        match self.homes[local.0] {
            Home::Block(_) => Ok(BackendValueType::Pointer),
            home => required_word(home.stored(), self.body.span),
        }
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
        let then = (backend_id(then), self.way(then, span)?);
        let otherwise = (backend_id(otherwise), self.way(otherwise, span)?);
        self.branch(condition, then, otherwise, span);
        Ok(())
    }

    /// Goes on in `next`, a block of the body.
    pub(super) fn go_to(
        &mut self,
        next: BlockId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let brought = self.way(next, span)?;
        self.jump(backend_id(next), brought, span);
        Ok(())
    }

    pub(super) fn jump(
        &mut self,
        target: BackendBlockId,
        brought: Vec<BackendValueId>,
        span: SourceSpan,
    ) {
        let arguments = self.edge(brought, span);
        self.instructions.push(BackendInstruction::Jump { target, arguments, span });
    }

    pub(super) fn branch(
        &mut self,
        condition: BackendValueId,
        (then_block, then): (BackendBlockId, Vec<BackendValueId>),
        (else_block, otherwise): (BackendBlockId, Vec<BackendValueId>),
        span: SourceSpan,
    ) {
        let (then_arguments, else_arguments) = (self.edge(then, span), self.edge(otherwise, span));
        self.instructions.push(BackendInstruction::Branch {
            condition,
            then_block,
            else_block,
            then_arguments,
            else_arguments,
            span,
        });
    }

    fn edge(&self, brought: Vec<BackendValueId>, span: SourceSpan) -> Vec<BackendEdgeArgument> {
        let brought = brought.into_iter();
        brought
            .map(|value| BackendEdgeArgument { value, ty: self.values.ty(value), span })
            .collect()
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
            let held = self.held.iter().filter(|(local, _)| needed.contains(local));
            self.arriving.insert(next, held.map(|(local, value)| (*local, *value)).collect());
            return Ok(Vec::new());
        }
        needed.iter().map(|local| self.held_by(*local, span)).collect()
    }

    /// What was lent goes back to its place, and the result to the caller.
    /// REQ-CG-0119
    fn returned(&mut self, span: SourceSpan) -> Result<(), BackendContractError> {
        for (local, LentWord { address, ty }) in &self.lent {
            let (address, ty, value) = (*address, *ty, self.held_by(*local, span)?);
            self.instructions.push(BackendInstruction::ScalarLoanStore {
                address,
                value,
                ty,
                span,
            });
        }
        let value = self.result(span)?;
        self.instructions.push(BackendInstruction::Return { value, span });
        Ok(())
    }

    /// The value that the body returns; `None` when the result lies where the caller takes it.
    /// REQ-CG-0122
    fn result(&mut self, span: SourceSpan) -> Result<Option<BackendValueId>, BackendContractError> {
        let Some(result) = self.body.result() else { return Ok(None) };
        match self.homes[result.0].stored() {
            Stored::Nothing | Stored::Bytes(_) => Ok(None),
            Stored::Word(_) | Stored::View(_) => {
                let found = self.home(result, span)?;
                self.word_at(&found, span).map(Some)
            }
        }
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
