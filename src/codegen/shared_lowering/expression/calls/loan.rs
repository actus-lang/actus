use crate::ast::{Argument, Expr, Role};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::SharedExpressionProvider;
use super::super::aggregate::{ElementPlace, lower_element_place};
use super::super::packed::{PackedArray, PackedField};

/// What a call gives back to the place that it lent: the place, and the address at which the
/// callee left the value.
pub(super) struct LoanWriteback {
    place: LentPlace,
    address: BackendValueId,
}

enum LentPlace {
    Binding(String, BackendValueType),
    Element(ElementPlace, BackendValueType),
    Field(AggregateFieldLoanPlace),
    PackedField(PackedField),
    /// The callee had the elements in an array of its own.
    PackedArray(Box<PackedArray>),
}

struct AggregateFieldLoanPlace {
    base: BackendValueId,
    aggregate_layout: crate::codegen::BackendLayout,
    offset: u32,
    field_layout: crate::codegen::BackendLayout,
    ty: BackendValueType,
}

/// The array field `array` of a pack as an argument with the role `role`: the callee takes an array, so
/// it gets the elements in one, and a field that it fills is written after the call. A callee
/// that hands on a view of its argument (`keeps_view`) can only be given a place of the storage.
/// REQ-CG-0076
pub(super) fn lower_packed_array_argument(
    provider: &mut SharedExpressionProvider<'_>,
    array: Box<PackedArray>,
    (role, keeps_view): (Option<Role>, bool),
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, Option<LoanWriteback>), BackendContractError> {
    if keeps_view || array.is_plain(provider) {
        return Ok((array.place(provider, instructions)?, None));
    }
    let copy = array.copy_out(provider, instructions)?;
    let lent = role == Some(Role::Ins);
    let writeback =
        lent.then_some(LoanWriteback { place: LentPlace::PackedArray(array), address: copy });
    Ok((copy, writeback))
}

/// The place of the storage of the caller that `value` is, for an `ins` parameter of `callee`.
pub(super) fn lower_aggregate_loan(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    (callee, layout): (&str, crate::codegen::BackendLayout),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    // A box lends its contents: the parameter takes their address.
    let value = super::super::boxed::contents_place(provider, value, span, instructions)?;
    let caller_owned_storage = match provider.value_type(value) {
        Some(BackendValueType::Aggregate { layout: value_layout })
        | Some(BackendValueType::Region { layout: value_layout })
        | Some(BackendValueType::Enum {
            layout: crate::codegen::BackendEnumLayout { layout: value_layout, .. },
        }) => value_layout == layout,
        Some(BackendValueType::Pointer) => provider
            .nominal_type(value)
            .and_then(|type_name| provider.layouts.layout_for(type_name))
            .is_some_and(|value_layout| value_layout == layout),
        _ => false,
    };
    if !caller_owned_storage {
        return Err(super::super::super::errors::unsupported(
            span,
            format!(
                "aggregate `ins` call argument for `{callee}` must resolve to caller-owned storage (value type: {:?}, nominal type: {:?}, expected layout: {:?})",
                provider.value_type(value),
                provider.nominal_type(value),
                layout
            ),
        ));
    }
    Ok(value)
}

pub(super) fn lower_scalar_loan_argument(
    provider: &mut SharedExpressionProvider<'_>,
    argument: &Argument,
    ty: BackendValueType,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, Option<LoanWriteback>), BackendContractError> {
    let (value, place) = match &argument.expression {
        // What is only observed comes back as it was.
        observed if argument.role != Some(Role::Ins) => {
            (provider.lower_expression(observed, instructions)?, None)
        }
        Expr::Identifier { name, .. } => (
            provider.lower_expression(&argument.expression, instructions)?,
            Some(LentPlace::Binding(name.clone(), ty)),
        ),
        Expr::Index { target, index, .. } => {
            let place = lower_element_place(provider, (target, index), span, instructions)?;
            let value = place.read(provider, span, instructions)?;
            (value, Some(LentPlace::Element(place, ty)))
        }
        Expr::FieldAccess { object, field, .. } => {
            let (value, place) =
                lower_field_loan(provider, (object, field), ty, span, instructions)?;
            (value, Some(place))
        }
        _ => {
            return Err(super::super::super::errors::unsupported(
                span,
                "scalar `ins` call arguments require an addressable place",
            ));
        }
    };
    let address = provider.allocate();
    instructions.push(BackendInstruction::ScalarLoanMaterialize {
        result: address,
        value,
        ty,
        span,
    });
    Ok((address, place.map(|place| LoanWriteback { place, address })))
}

fn lower_field_loan(
    provider: &mut SharedExpressionProvider<'_>,
    (object, field): (&Expr, &str),
    ty: BackendValueType,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, LentPlace), BackendContractError> {
    let base = provider.lower_expression(object, instructions)?;
    let base = super::super::boxed::contents_place(provider, base, span, instructions)?;
    let type_name = provider.nominal_type(base).cloned().ok_or_else(|| {
        super::super::super::errors::unsupported(span, "ins field place has no aggregate type")
    })?;
    if let Some(packed) = PackedField::of(provider, base, (&type_name, field), span) {
        return Ok((packed.read(provider, instructions), LentPlace::PackedField(packed)));
    }
    let aggregate_layout = provider.layouts.layout_for(&type_name).ok_or_else(|| {
        super::super::super::errors::unsupported(span, "ins field place has no aggregate layout")
    })?;
    let metadata = provider.layouts.field_for(&type_name, field).ok_or_else(|| {
        super::super::super::errors::unsupported(span, "ins field place has no field layout")
    })?;
    let value = provider.allocate_value(ty);
    instructions.push(BackendInstruction::AggregateFieldLoad {
        result: value,
        base,
        aggregate_layout,
        offset: metadata.offset,
        field_layout: metadata.layout,
        ty,
        span,
    });
    let place = AggregateFieldLoanPlace {
        base,
        aggregate_layout,
        offset: metadata.offset,
        field_layout: metadata.layout,
        ty,
    };
    Ok((value, LentPlace::Field(place)))
}

pub(super) fn append_loan_writebacks(
    provider: &mut SharedExpressionProvider<'_>,
    writebacks: Vec<LoanWriteback>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    writebacks
        .into_iter()
        .try_for_each(|writeback| append_writeback(provider, writeback, span, instructions))
}

fn append_writeback(
    provider: &mut SharedExpressionProvider<'_>,
    LoanWriteback { place, address }: LoanWriteback,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let returned = |provider: &mut SharedExpressionProvider<'_>,
                    ty,
                    instructions: &mut Vec<BackendInstruction>| {
        let result = provider.allocate_value(ty);
        instructions.push(BackendInstruction::ScalarLoanLoad { result, address, ty, span });
        result
    };
    match place {
        LentPlace::Binding(name, ty) => {
            let value = returned(provider, ty, instructions);
            // The place still holds a value of the type it held: a box stays one.
            let held = provider.binding_value(&name).and_then(|held| provider.nominal_type(held));
            if let Some(type_name) = held.cloned() {
                provider.remember_nominal_type(value, type_name);
            }
            super::super::state::set_binding_value(provider, &name, value);
        }
        LentPlace::Element(place, ty) => {
            let value = returned(provider, ty, instructions);
            place.write(provider, value, span, instructions)?;
        }
        LentPlace::Field(field) => {
            let value = returned(provider, field.ty, instructions);
            instructions.push(BackendInstruction::AggregateFieldStore {
                base: field.base,
                aggregate_layout: field.aggregate_layout,
                offset: field.offset,
                field_layout: field.field_layout,
                value,
                ty: field.ty,
                span,
            });
        }
        LentPlace::PackedField(field) => {
            let value = returned(provider, field.ty(), instructions);
            field.write(provider, value, instructions)?;
        }
        LentPlace::PackedArray(array) => array.copy_in(provider, address, instructions)?,
    }
    Ok(())
}
