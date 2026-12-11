//! The place of the contents of a box (ADR-0147). The value of a box is the
//! address of its block, and the contents start there, so a field, an element
//! and an argument reach them through the box's value without a copy.

use crate::ast::TypeName;
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::errors::unsupported;
use super::super::scalar_types::backend_value_type;
use super::SharedExpressionProvider;

/// REQ-STD-0020: the value whose fields or elements a place of `value` has:
/// the contents of a box, and any other value itself.
pub(super) fn contents_place(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let place = contents_view(provider, value, span, instructions)?;
    let aggregate = matches!(provider.value_type(place), Some(BackendValueType::Aggregate { .. }));
    if aggregate && place != value {
        provider.remember_aggregate_place(place);
    }
    Ok(place)
}

/// REQ-STD-0020: what a view of `value` observes: the contents of a box, and any other value
/// itself. It is never copied, as a value that is read out of a place is.
pub(super) fn contents_view(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let contents = provider.nominal_type(value).and_then(TypeName::boxed_contents).cloned();
    let Some(contents) = contents else { return Ok(value) };
    let layout = provider.layouts.layout_for(&contents);
    let (ty, layout) = backend_value_type(provider.layouts, &contents)
        .zip(layout)
        .ok_or_else(|| unsupported(span, format!("`{contents}` in a box has no layout")))?;
    let place = provider.allocate_value(ty);
    provider.remember_nominal_type(place, contents);
    instructions.push(BackendInstruction::AggregateFieldLoad {
        result: place,
        base: value,
        aggregate_layout: layout,
        offset: 0,
        field_layout: layout,
        ty,
        span,
    });
    Ok(place)
}
