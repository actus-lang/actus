use super::super::super::{
    BackendContractError, BackendInstruction, BackendValueId, BackendValueType,
};
use super::super::BodyLowering;
use super::super::contract::unsupported;
use super::carried::range_binding_type;
use super::{LoopBlocks, LoopValues, initial_loop_arguments};
use crate::ast::{Block, Expr, ForBinding};
use crate::lexer::SourceSpan;

/// The integer types of a loop: the one that its index has in the body, and the one that the
/// loop counts with, which is another one only when the end is no number of the type of the index.
#[derive(Clone, Copy)]
pub(in crate::codegen::body) struct CountTypes {
    pub(super) index: BackendValueType,
    pub(super) counter: BackendValueType,
}

pub(super) struct RangeSetup {
    pub(super) types: CountTypes,
    pub(super) end_value: BackendValueId,
    pub(super) carried: Vec<super::CarriedBinding>,
    pub(super) ids: LoopValues,
    pub(super) blocks: LoopBlocks,
}

pub(super) struct RangeBodyInput<'a> {
    pub(super) body_id: super::BackendBlockId,
    pub(super) increment_id: super::BackendBlockId,
    pub(super) continuation_id: super::BackendBlockId,
    pub(super) binding: &'a ForBinding,
    pub(super) types: CountTypes,
    pub(super) body: &'a Block,
    pub(super) ids: &'a LoopValues,
    pub(super) carried: &'a [super::CarriedBinding],
    pub(super) span: SourceSpan,
}

impl<P: super::super::BackendExpressionProvider> BodyLowering<'_, P> {
    pub(super) fn prepare_range_loop(
        &mut self,
        binding: &ForBinding,
        (start, end): (&Expr, &Expr),
        body: &Block,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<RangeSetup, BackendContractError> {
        if !self.provider.supports_range_loops() {
            return Err(unsupported(span, "range loop"));
        }
        // An annotated binding gives its type to plain literal bounds; an
        // unannotated one takes the type of the range's start.
        let (index_type, start_value) = match binding.ty.as_deref() {
            Some(name) => {
                let index_type = range_binding_type(Some(name), span)?;
                let start = typed_bound(start, index_type);
                (index_type, self.provider.lower_expression(&start, instructions)?)
            }
            None => {
                let start_value = self.provider.lower_expression(start, instructions)?;
                let start_type = self.provider.value_type(start_value);
                (
                    range_binding_type(None, span).map(|default| start_type.unwrap_or(default))?,
                    start_value,
                )
            }
        };
        if !matches!(index_type, BackendValueType::Integer { .. }) {
            return Err(unsupported(span, "range binding must have an integer type"));
        }
        let end = typed_bound(end, index_type);
        let end_value = self.provider.lower_expression(&end, instructions)?;
        let types = CountTypes { index: index_type, counter: index_type };
        self.enter_range_loop(types, (start_value, end_value), body, span, instructions)
    }

    /// The setup of a loop over the indexes of an array of `capacity` elements. The index has the
    /// type that the binding declares, or is an `Int`. The type holds every index, and the end of
    /// the range may be the one number behind it: `u8` counts 256 elements in a wider type.
    /// REQ-TYPE-0074
    pub(super) fn prepare_array_loop(
        &mut self,
        binding: &ForBinding,
        capacity: u32,
        body: &Block,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<RangeSetup, BackendContractError> {
        let index = range_binding_type(binding.ty.as_deref(), span)?;
        let holds_end =
            index.integer_bounds().is_some_and(|(_, largest)| u128::from(capacity) <= largest);
        let wide = BackendValueType::Integer { signed: true, width: 64 };
        let types = CountTypes { index, counter: if holds_end { index } else { wide } };
        let mut bound = |value: u64| {
            let result = self.provider.allocate_value(types.counter);
            instructions.push(BackendInstruction::Constant {
                result,
                ty: types.counter,
                value,
                span,
            });
            result
        };
        let bounds = (bound(0), bound(u64::from(capacity)));
        self.enter_range_loop(types, bounds, body, span, instructions)
    }

    /// Jumps into the header of a loop that counts from the first of the `bounds` to the second.
    fn enter_range_loop(
        &mut self,
        types: CountTypes,
        (start_value, end_value): (BackendValueId, BackendValueId),
        body: &Block,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<RangeSetup, BackendContractError> {
        let carried = self.collect_carried_bindings(body, span)?;
        let ids = self.allocate_loop_values(types, &carried);
        let blocks = self.allocate_loop_blocks();
        instructions.push(BackendInstruction::Jump {
            target: blocks.header,
            arguments: initial_loop_arguments(start_value, types.counter, &carried, span),
            span,
        });
        Ok(RangeSetup { types, end_value, carried, ids, blocks })
    }
}

/// `bound` with an integer literal given the suffix of `index_type`, so a
/// plain literal takes the binding's type instead of `Int`. REQ-CG-0048: it is the same literal,
/// so it keeps its identity.
fn typed_bound(bound: &Expr, index_type: BackendValueType) -> Expr {
    let (
        Expr::Integer { value, suffix: None, span, id },
        BackendValueType::Integer { signed, width },
    ) = (bound, index_type)
    else {
        return bound.clone();
    };
    let sign = if signed { 'i' } else { 'u' };
    Expr::Integer {
        value: value.clone(),
        suffix: Some(format!("{sign}{width}")),
        span: *span,
        id: *id,
    }
}
