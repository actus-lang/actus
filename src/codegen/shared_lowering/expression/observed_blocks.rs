//! The blocks of the values that only a view observes (ADR-0125, REQ-CLEAN-0093).
//!
//! A value of 64 KiB or more that is made where a field or a payload observes it is in a block of
//! its own (REQ-CG-0026), and no participant of the program owns it. The body that it is made in
//! does: the body of the verb, or of the innermost loop, where each turn makes it again. A slot in
//! the frame holds the address of the block. It is empty where the verb starts and after a turn of
//! the loop, so every way out of the body releases the block that the path to it made.

use std::collections::BTreeSet;

use crate::ast::Expr;
use crate::codegen::abi::{OPTION_NONE, OPTION_SOME};
use crate::codegen::signature::pointer_layout;
use crate::codegen::{
    BackendContractError, BackendEnumLayout, BackendInstruction, BackendLayout, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::errors::unsupported;
use super::SharedExpressionProvider;
use super::cleanup::release_block;

/// A block that a body owns: the scope of the body among the open ones, the slot with the address
/// of the block, and the layout of the value in it.
struct ObservedBlock {
    scope: usize,
    slot: BackendValueId,
    layout: BackendLayout,
}

#[derive(Default)]
pub(super) struct ObservedBlocks {
    /// The blocks of the open bodies, in the order in which they are made.
    owned: Vec<ObservedBlock>,
    /// Where the bodies of the open loops lie among the open scopes.
    loops: Vec<usize>,
    /// The bindings that the lowering declares, which the analysis does not release.
    steps: BTreeSet<String>,
    /// What an empty slot holds.
    empty: Option<BackendValueId>,
    /// What makes the slots, where the verb starts.
    prologue: Vec<BackendInstruction>,
}

impl SharedExpressionProvider<'_> {
    /// Records that the next scope is the body of a loop.
    pub(super) fn enter_loop_body(&mut self) {
        self.observed_blocks.loops.push(self.scope_spans.len());
    }

    /// Ends the body of the innermost loop. Each way out of it has released its blocks.
    pub(super) fn exit_loop_body(&mut self) {
        let body = self.observed_blocks.loops.pop();
        self.observed_blocks.owned.retain(|block| body.is_none_or(|body| block.scope < body));
    }

    /// Records that the lowering itself declares the binding `name`.
    pub(super) fn remember_step(&mut self, name: &str) {
        self.observed_blocks.steps.insert(name.to_owned());
    }

    /// The instructions that make the slots of the blocks, where the verb starts.
    pub(super) fn take_observed_prologue(&mut self) -> Vec<BackendInstruction> {
        std::mem::take(&mut self.observed_blocks.prologue)
    }

    /// Where the bodies that a `break` or a `continue` leaves start among the open scopes.
    pub(super) fn innermost_body(&self) -> usize {
        self.observed_blocks.loops.last().copied().unwrap_or(0)
    }
}

/// Gives the block of `value`, which `expression` is where a field or a payload observes it, to
/// the body that it is made in, when no participant owns it.
/// REQ-CLEAN-0093
pub(in crate::codegen::shared_lowering) fn own_observed_block(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let mut made = expression.ungrouped();
    while let Expr::Borrow { expression, .. } = made {
        made = expression.ungrouped();
    }
    let steps = &provider.observed_blocks.steps;
    let held = made.place_root().is_some_and(|root| !steps.contains(root));
    let Some(BackendValueType::Aggregate { layout }) = provider.value_type(value) else {
        return Ok(());
    };
    if held || !provider.is_heap_owned_aggregate(value) {
        return Ok(());
    }
    let word = pointer_layout(provider.layouts)
        .ok_or_else(|| unsupported(span, "the target has no pointer layout"))?;
    let slot = empty_slot(provider, word, span);
    let block = address(provider, Some(value), word, span, instructions);
    store(slot, block, word, span, instructions);
    let scope = provider.innermost_body();
    provider.observed_blocks.owned.push(ObservedBlock { scope, slot, layout });
    Ok(())
}

/// Releases the blocks that the bodies from the open scope `first` on own, the last one made
/// first, where control leaves them.
/// REQ-CLEAN-0093
pub(super) fn release_observed_blocks(
    provider: &mut SharedExpressionProvider<'_>,
    first: usize,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) {
    let left = provider.observed_blocks.owned.iter().rev().filter(|block| block.scope >= first);
    let left = left.map(|block| (block.slot, block.layout)).collect::<Vec<_>>();
    let (Some(word), Some(empty)) =
        (pointer_layout(provider.layouts), provider.observed_blocks.empty)
    else {
        return;
    };
    for (slot, layout) in left {
        let ty = BackendValueType::NichePointerOption { layout: word };
        let held = provider.allocate();
        provider.remember_value(held, ty);
        instructions.push(BackendInstruction::ScalarLoanLoad {
            result: held,
            address: slot,
            ty,
            span,
        });
        release_block(held, layout, span, instructions);
        store(slot, empty, word, span, instructions);
    }
}

/// A new slot that holds no block where the verb starts.
fn empty_slot(
    provider: &mut SharedExpressionProvider<'_>,
    word: BackendLayout,
    span: SourceSpan,
) -> BackendValueId {
    let mut prologue = provider.take_observed_prologue();
    let empty = match provider.observed_blocks.empty {
        Some(empty) => empty,
        None => address(provider, None, word, span, &mut prologue),
    };
    let slot = provider.allocate();
    provider.remember_value(slot, BackendValueType::Pointer);
    prologue.push(BackendInstruction::ScalarLoanMaterialize {
        result: slot,
        value: empty,
        ty: BackendValueType::NichePointerOption { layout: word },
        span,
    });
    provider.observed_blocks.empty = Some(empty);
    provider.observed_blocks.prologue = prologue;
    slot
}

/// The address of `block`, or of none, as a slot holds it.
fn address(
    provider: &mut SharedExpressionProvider<'_>,
    block: Option<BackendValueId>,
    word: BackendLayout,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::NichePointerOption { layout: word });
    instructions.push(BackendInstruction::EnumConstruct {
        result,
        discriminant: if block.is_some() { OPTION_SOME } else { OPTION_NONE },
        payload: block,
        layout: BackendEnumLayout {
            layout: word,
            discriminant_offset: 0,
            discriminant_size: 4,
            payload_offset: 0,
            payload: None,
            niche_pointer: true,
        },
        payload_type: block.map(|_| BackendValueType::Pointer),
        span,
    });
    result
}

fn store(
    slot: BackendValueId,
    value: BackendValueId,
    word: BackendLayout,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) {
    let ty = BackendValueType::NichePointerOption { layout: word };
    instructions.push(BackendInstruction::ScalarLoanStore { address: slot, value, ty, span });
}
