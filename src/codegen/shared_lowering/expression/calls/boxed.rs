//! A call of `box` (ADR-0147). Every part of the value is evaluated first, in
//! source order; then the runtime lends a block or reports that it has none;
//! then the parts are written into the block, or the owners among them are
//! released as the analysis planned. No storage of the value's size exists
//! outside the block.

use crate::ast::{Expr, WrittenValue};
use crate::codegen::abi::{RESULT_ERR, RESULT_OK};
use crate::codegen::{
    BackendAggregateField, BackendCleanupBridge, BackendContractError, BackendEnumLayout,
    BackendExpressionProvider, BackendFieldLayout, BackendInstruction, BackendIntegerCompareOp,
    BackendLayout, BackendValueId, BackendValueType, SymbolIdentity,
};
use crate::lexer::SourceSpan;

use super::super::super::errors::{expression_span, unsupported};
use super::super::super::exits::{BoxConstruction, StepRelease};
use super::super::SharedExpressionProvider;
use super::super::cleanup::{emit_steps_when, release_moved_storage};

/// The parts of a value that a call of `box` writes into the block, and the
/// value of the expression that each one which is handed over came from.
#[derive(Default)]
struct Parts {
    fields: Vec<BackendAggregateField>,
    sources: Vec<(SourceSpan, BackendValueId)>,
}

/// REQ-STD-0019: a call of `box` writes the value into its block, never into the frame first.
pub(super) fn lower_box_call(
    provider: &mut SharedExpressionProvider<'_>,
    call: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::Call { callee, arguments, span, .. } = call else {
        return Err(unsupported(expression_span(call), "call expression expected"));
    };
    let construction = provider.exits.and_then(|exits| exits.box_call(*span)).ok_or_else(|| {
        unsupported(*span, "internal compiler error: the analysis did not record this `box`")
    })?;
    let [argument] = arguments.as_slice() else {
        return Err(unsupported(*span, "internal compiler error: `box` takes one argument"));
    };
    let layout = provider
        .layouts
        .layout_for(&construction.contents)
        .ok_or_else(|| unsupported(*span, "the contents of the box have no neutral layout"))?;
    let mut parts = Parts::default();
    let place = BackendFieldLayout {
        offset: 0,
        layout,
        ty: construction.contents.clone(),
        indirect: false,
    };
    lower_parts(provider, &place, &argument.expression, &mut parts, instructions)?;
    let result = call_allocator(provider, callee, layout, *span, instructions)?;
    let Some(BackendValueType::Enum { layout: result_layout }) = provider.value_type(result) else {
        return Err(unsupported(*span, "`box` has no result layout"));
    };
    let outcome = Outcome::read(provider, (result, result_layout), *span, instructions);
    if !parts.fields.is_empty() {
        let condition = outcome.is(provider, RESULT_OK, instructions);
        let base = outcome.block(provider, instructions);
        let fields = std::mem::take(&mut parts.fields);
        instructions.push(BackendInstruction::AggregateInitializeWhen {
            condition,
            base,
            layout,
            fields,
            span: *span,
        });
    }
    release_handed_over(provider, construction, &parts, &outcome, instructions)?;
    Ok(result)
}

/// Evaluates the parts of `value`, which is written at `place` in the block: the
/// fields of a struct literal and the payload of a variant, each a value that
/// may have parts of its own. An array constructor has none, because the block
/// is zeroed. Any other value is one part.
fn lower_parts(
    provider: &mut SharedExpressionProvider<'_>,
    place: &BackendFieldLayout,
    value: &Expr,
    parts: &mut Parts,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let written = value.written_value().filter(|_| !place.indirect);
    match written {
        Some(WrittenValue::ZeroedArray) => return Ok(()),
        Some(WrittenValue::Literal(fields)) if !provider.layouts.is_pack(&place.ty) => {
            for field in fields {
                let slot = provider.layouts.field_for(&place.ty, &field.name).ok_or_else(|| {
                    unsupported(field.span, format!("field `{}` has no layout", field.name))
                })?;
                let slot = BackendFieldLayout { offset: place.offset + slot.offset, ..slot };
                lower_parts(provider, &slot, &field.value, parts, instructions)?;
            }
            return Ok(());
        }
        Some(WrittenValue::Variant { variant, arguments, .. }) => {
            if let Some(slots) = variant_slots(provider, place, variant) {
                write_tag(provider, place, variant, parts, expression_span(value), instructions)?;
                // Every slot has storage here, so each takes an argument.
                let named = slots.iter().map(|(name, _)| (name.as_str(), true)).collect::<Vec<_>>();
                let names = crate::semantic::argument_names(arguments);
                let filled = crate::semantic::slots_stood_for(names, &named);
                for (argument, slot) in arguments.iter().zip(filled) {
                    let (_, slot) = slot.and_then(|place| slots.get(place)).ok_or_else(|| {
                        unsupported(
                            expression_span(value),
                            "internal compiler error: this argument has no payload field",
                        )
                    })?;
                    lower_parts(provider, slot, &argument.expression, parts, instructions)?;
                }
                return Ok(());
            }
        }
        Some(WrittenValue::Literal(_)) | None => {}
    }
    let part = super::super::aggregate::lower_slot(provider, place, value, instructions)?;
    // A view is not handed over: what it observes keeps its owner.
    if !place.indirect {
        parts.sources.push((expression_span(value.ungrouped()), part.value));
    }
    parts.fields.push(part);
    Ok(())
}

/// The places of the payload of `variant` in the enum value at `place`, each by
/// the name of its payload field. `None` for a value that is one word, such as
/// an `Option` of a view or a variant of an enum that has no payload, and for a
/// payload without storage.
fn variant_slots(
    provider: &SharedExpressionProvider<'_>,
    place: &BackendFieldLayout,
    variant: &str,
) -> Option<Vec<(String, BackendFieldLayout)>> {
    let layout = provider.enum_layout(&place.ty).filter(|layout| !layout.niche_pointer)?;
    layout.payload?;
    let fields = provider.enum_variant_payload_fields(&place.ty, variant)?;
    if fields.iter().any(|field| field.layout.size == 0) {
        return None;
    }
    let start = place.offset + layout.payload_offset;
    let slots = fields.into_iter().map(|field| {
        let indirect = field.ty.reference_role.is_some();
        let (offset, layout, ty) = (start + field.offset, field.layout, field.ty);
        (field.name, BackendFieldLayout { offset, layout, ty, indirect })
    });
    Some(slots.collect())
}

/// Adds the tag of `variant` to the parts of the enum value at `place`.
fn write_tag(
    provider: &mut SharedExpressionProvider<'_>,
    place: &BackendFieldLayout,
    variant: &str,
    parts: &mut Parts,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let missing = || unsupported(span, "internal compiler error: an enum value has no tag");
    let layout = provider.enum_layout(&place.ty).ok_or_else(missing)?;
    let (tag, _) = provider.enum_variant(&place.ty, variant).ok_or_else(missing)?;
    let value = provider.allocate_value(TAG);
    instructions.push(BackendInstruction::Constant {
        result: value,
        ty: TAG,
        value: u64::from(tag),
        span,
    });
    let size = u32::from(layout.discriminant_size);
    parts.fields.push(BackendAggregateField {
        offset: place.offset + layout.discriminant_offset,
        layout: BackendLayout { size, alignment: size },
        value,
        ty: TAG,
    });
    Ok(())
}

/// REQ-STD-0018: asks the runtime for a zeroed block for a value of `layout`.
/// It writes `Ok` with the block, or the error when it has none, into the slot
/// of the call's result (REQ-FFI-0001).
fn call_allocator(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &str,
    layout: BackendLayout,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let word = BackendValueType::Integer { signed: false, width: 64 };
    let mut arguments = Vec::with_capacity(2);
    for value in [layout.size, layout.alignment] {
        let result = provider.allocate_value(word);
        let value = u64::from(value);
        instructions.push(BackendInstruction::Constant { result, ty: word, value, span });
        arguments.push(result);
    }
    let result_type = provider
        .return_type_for(callee)
        .flatten()
        .ok_or_else(|| unsupported(span, "`box` has no result type"))?;
    let result = provider.allocate_value(result_type);
    super::lowering::remember_return_metadata(provider, result, callee);
    instructions.push(BackendInstruction::Call {
        callee: SymbolIdentity::external_raw(crate::runtime::BOXED_ALLOCATE_SYMBOL)
            .map_err(|error| unsupported(span, error.to_string()))?,
        arguments,
        result: Some(result),
        span,
    });
    Ok(result)
}

/// What the allocator answered: the `Result` and its tag.
struct Outcome {
    result: BackendValueId,
    layout: BackendEnumLayout,
    tag: BackendValueId,
    span: SourceSpan,
}

const TAG: BackendValueType = BackendValueType::Integer { signed: false, width: 32 };

impl Outcome {
    fn read(
        provider: &mut SharedExpressionProvider<'_>,
        (result, layout): (BackendValueId, BackendEnumLayout),
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Self {
        let tag = provider.allocate_value(TAG);
        let subject = result;
        instructions.push(BackendInstruction::EnumDiscriminant {
            result: tag,
            subject,
            layout,
            span,
        });
        Self { result, layout, tag, span }
    }

    /// Whether the answer is the variant `tag`.
    fn is(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        tag: u32,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let span = self.span;
        let right = provider.allocate_value(TAG);
        instructions.push(BackendInstruction::Constant {
            result: right,
            ty: TAG,
            value: u64::from(tag),
            span,
        });
        let result = provider.allocate_value(BackendValueType::Bool);
        instructions.push(BackendInstruction::IntegerCompare {
            result,
            operation: BackendIntegerCompareOp::Equals,
            left: self.tag,
            right,
            signed: false,
            span,
        });
        result
    }

    /// The block of an `Ok` answer.
    fn block(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let result = provider.allocate_value(BackendValueType::Pointer);
        instructions.push(BackendInstruction::EnumPayload {
            result,
            subject: self.result,
            layout: self.layout,
            payload_type: BackendValueType::Pointer,
            span: self.span,
        });
        result
    }
}

/// Runs, when there is no block, the release of every owner handed over for a
/// part of the value, in the order the analysis planned. The storage a large
/// part was held in is freed on both paths: its bytes are in the block, or
/// its owners are released.
/// REQ-STD-0022
fn release_handed_over(
    provider: &mut SharedExpressionProvider<'_>,
    construction: &BoxConstruction,
    parts: &Parts,
    outcome: &Outcome,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let span = outcome.span;
    if !construction.owners.is_empty() {
        let failed = Some(outcome.is(provider, RESULT_ERR, instructions));
        for (source, release) in &construction.owners {
            let part = parts.sources.iter().find(|(at, _)| at == source);
            let (_, value) = part.ok_or_else(|| {
                unsupported(*source, "internal compiler error: this owner is no part of the box")
            })?;
            let mut steps = release.steps.clone();
            steps.retain(|step| {
                let StepRelease::Bridge(resolved) = &step.release else { return true };
                !matches!(resolved.descriptor.bridge, BackendCleanupBridge::AggregateDrop { .. })
            });
            let owner = (*value, failed);
            emit_steps_when(provider, owner, &release.action, &steps, span, instructions);
        }
    }
    for (_, value) in &parts.sources {
        release_moved_storage(provider, *value, span, instructions);
    }
    Ok(())
}
