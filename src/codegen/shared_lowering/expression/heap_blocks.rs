//! The heap blocks of large aggregates (ADR-0125, REQ-CG-0026, REQ-CLEAN-0084).
//! A struct or an array of 64 KiB or more is kept in a heap block of its own
//! instead of stack storage. Every owner of such a value holds a block that it
//! alone owns, so the block is released exactly once: by the scope that ends
//! the owner, by the assignment that replaces the value, or by the return that
//! copies it into the caller's return slot. A move hands the block over
//! unchanged.

use crate::ast::Expr;
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType, LARGE_AGGREGATE_THRESHOLD,
};
use crate::lexer::SourceSpan;

use super::SharedExpressionProvider;

/// Gives a large aggregate `value` a heap block of its own when it has none:
/// a parameter or the merge of a conditional is storage that no owner of this
/// verb releases. (A call result, which lives in the caller's return slot, is
/// a place and was copied already.) A value that already owns its block is
/// returned unchanged: an owner takes it over.
/// REQ-CG-0026
pub(super) fn own_large_value(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    match provider.is_heap_owned_aggregate(value) {
        true => value,
        false => copy_large_value(provider, value, span, instructions),
    }
}

/// `value`, copied into a heap block of its own when it is a large aggregate.
/// REQ-CG-0026
pub(super) fn copy_large_value(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let Some(BackendValueType::Aggregate { layout }) = provider.value_type(value) else {
        return value;
    };
    if layout.size < LARGE_AGGREGATE_THRESHOLD {
        return value;
    }
    let copy = provider.allocate_value(BackendValueType::Aggregate { layout });
    if let Some(type_name) = provider.nominal_type(value).cloned() {
        provider.remember_nominal_type(copy, type_name);
    }
    instructions.push(BackendInstruction::AggregateCopy {
        result: copy,
        source: value,
        layout,
        frame: false,
        span,
    });
    provider.remember_heap_owned_aggregate(copy, layout);
    copy
}

/// The header of a view of a `Buffer` at `place`, a field or a payload, in the frame of the verb.
/// The holder may be given another view, or end, while the one that was read is observed.
/// REQ-CG-0045
pub(super) fn read_view_header(
    provider: &mut SharedExpressionProvider<'_>,
    place: BackendValueId,
    layout: crate::codegen::BackendLayout,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let view = provider.allocate_value(BackendValueType::Pointer);
    instructions.push(BackendInstruction::AggregateCopy {
        result: view,
        source: place,
        layout,
        frame: true,
        span,
    });
    view
}

/// Releases the heap block of the value that the owner `name` holds before the
/// assignment at `span` gives it a new one (bug #236). The block is released
/// only when the owner holds its value (it was not moved or dropped, whose
/// block belongs to the new owner or was released) and no release that
/// analysis planned for the assignment releases the old value already.
/// REQ-CLEAN-0084, REQ-CLEAN-0021
pub(super) fn release_replaced_block(
    provider: &mut SharedExpressionProvider<'_>,
    name: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) {
    let Some(exits) = provider.exits else { return };
    if exits.revives(span) || exits.replacement(span).is_some() {
        return;
    }
    let Some(old) = provider.binding_value(name) else { return };
    super::cleanup::release_heap_block(provider, old, span, instructions);
}

/// What the binding declared at `span` holds of `value`: a view holds the place
/// that it observes, and any other binding holds a value in storage of its own.
/// REQ-CG-0043
pub(super) fn bound_value(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    if provider.observes(span) {
        return Ok(value);
    }
    provider.materialize_aggregate_assignment(value, span, instructions)
}

/// The value a `return` of this verb hands to its caller: a large aggregate
/// that the verb returns as an owner is in a heap block of its own, which the
/// back end releases once it has copied the value into the caller's return
/// slot (REQ-CLEAN-0084). A view (`-> abs T`) is returned as it is.
pub(super) fn returned_value(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    if !provider.returns_owned_value {
        return Ok(value);
    }
    // A moved field is still in the storage of its owner, which the return releases.
    let value = provider.materialize_aggregate_assignment(value, span, instructions)?;
    Ok(own_large_value(provider, value, span, instructions))
}

/// The value that `expression` moved, in storage of its own: a struct, an
/// array or an enum read out of a field or an element is still in the storage
/// of the owner it moved out of.
/// REQ-CG-0034
pub(super) fn take_moved_value(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    match expression {
        Expr::Grouping { expression, .. } => {
            take_moved_value(provider, expression, value, span, instructions)
        }
        Expr::FieldAccess { .. } | Expr::Index { .. } => {
            provider.materialize_aggregate_assignment(value, span, instructions)
        }
        _ => Ok(value),
    }
}

impl SharedExpressionProvider<'_> {
    /// Releases the heap block of the large aggregate `payload` once an enum
    /// constructor has copied it into the enum's own storage: the payload
    /// moved into the enum, and only the block that held it is left. A view
    /// payload, stored as an address, and a value that owns no block are left
    /// alone.
    /// REQ-CG-0029, REQ-CLEAN-0084
    pub(in crate::codegen::shared_lowering) fn release_stored_payload(
        &mut self,
        payload: Option<BackendValueId>,
        payload_type: Option<BackendValueType>,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        if let (Some(payload), Some(BackendValueType::Aggregate { .. })) = (payload, payload_type) {
            super::cleanup::release_moved_storage(self, payload, span, instructions);
        }
    }
}
