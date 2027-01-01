//! The instructions of one function while they are written: its values, its blocks and the places
//! of its frame.

use std::collections::BTreeMap;

use crate::codegen::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendInstruction, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::LocalId;

use super::super::errors::unsupported;
use super::ends::EndFunctions;
use super::homes::{UnitTypes, Values};

/// The word that each participant holds, of those that are one.
pub(super) type Held = BTreeMap<LocalId, BackendValueId>;

/// A function while its instructions are written.
pub(super) struct FunctionWriter<'a> {
    pub(super) types: &'a UnitTypes<'a>,
    pub(super) ends: &'a EndFunctions<'a>,
    pub(super) values: Values,
    /// What the participants of a body hold where control is.
    pub(super) held: Held,
    /// The instructions that give the places of the frame their addresses.
    pub(super) frame: Vec<BackendInstruction>,
    /// The block that is written, and its instructions.
    current: (BackendBlockId, Vec<BackendBlockParameter>),
    pub(super) instructions: Vec<BackendInstruction>,
    written: Vec<BackendBlock>,
    /// The number of the next block that no block of a body stands for.
    next_block: u32,
}

impl<'a> FunctionWriter<'a> {
    /// A function whose first block has the number 0. The blocks below `next_block` belong to a
    /// body.
    pub(super) fn new(ends: &'a EndFunctions<'a>, next_block: u32) -> Self {
        Self {
            types: ends.types,
            ends,
            values: Values::default(),
            held: Held::new(),
            frame: Vec::new(),
            current: (BackendBlockId(0), Vec::new()),
            instructions: Vec::new(),
            written: Vec::new(),
            next_block,
        }
    }

    /// The blocks of the function. The first one begins with the places of the frame.
    pub(super) fn blocks(mut self) -> Vec<BackendBlock> {
        self.finish();
        if let Some(first) = self.written.first_mut() {
            first.instructions.splice(0..0, self.frame);
        }
        self.written
    }
}

impl FunctionWriter<'_> {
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

    /// The word that the participant `local` holds.
    pub(super) fn held_by(
        &self,
        local: LocalId,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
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
}
