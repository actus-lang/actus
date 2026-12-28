//! Calls on `abs dynamic` role objects (ADR-0017, REQ-CG-0012). A concrete
//! value given where a dynamic object is expected becomes a record of its
//! data address and the vtable of its type, and a call on a dynamic object is
//! an indirect call through the slot of the method in that vtable.

use crate::ast::{Argument, TypeName};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::semantic::MethodId;

use super::super::super::dynamic_dispatch::VtableSpec;
use super::super::super::errors::unsupported;
use super::super::SharedExpressionProvider;
use super::arguments::{self, ArgumentShape};
use super::{loan, resolution};

/// REQ-CG-0012, REQ-CG-0013: the dynamic object that `value` is for a parameter of `role`.
/// A dynamic object of that role is passed on as it is; a value of a concrete
/// type gets a record of its address and the vtable of the role for its type.
/// The record only names the participant and its role table; it owns nothing.
pub(super) fn to_dynamic_object(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    role: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    if let Some(held) = provider.dynamic_object_role(value) {
        return if held == role {
            Ok(value)
        } else {
            Err(unsupported(span, format!("dynamic object of role `{held}` given as `{role}`")))
        };
    }
    let target = provider
        .nominal_type(value)
        .cloned()
        .ok_or_else(|| unsupported(span, "dynamic object source has no concrete type"))?;
    let vtable = vtable_of(provider, &target, role).ok_or_else(|| {
        unsupported(span, format!("`{}` has no vtable for role `{role}`", target.name))
    })?;
    let value = word_address(provider, value, span, instructions);
    let by_address = matches!(
        provider.value_type(value),
        Some(
            BackendValueType::Aggregate { .. }
                | BackendValueType::Enum { .. }
                | BackendValueType::Region { .. }
                | BackendValueType::Pointer
        )
    );
    if !vtable.receiver_by_address || !by_address {
        return Err(unsupported(
            span,
            format!(
                "a dynamic `{role}` object of `{}`, whose value is not held in memory",
                target.name
            ),
        ));
    }
    let result = provider.allocate_value(BackendValueType::Pointer);
    instructions.push(BackendInstruction::DynamicObjectConstruct {
        result,
        data: value,
        vtable: vtable.symbol.clone(),
        slots: vtable.slots.clone(),
        span,
    });
    provider.remember_dynamic_object(result, role);
    Ok(result)
}

/// The address of `value`: a place in the frame that holds the value, when it is one word.
pub(in crate::codegen::shared_lowering::expression) fn word_address(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let Some(ty @ BackendValueType::Integer { .. }) = provider.value_type(value) else {
        return value;
    };
    let result = provider.allocate_value(BackendValueType::Pointer);
    instructions.push(BackendInstruction::ScalarLoanMaterialize { result, value, ty, span });
    result
}

/// The vtable of `role` for a value of the type `target`. A box that does not
/// perform the role lends its contents, which start at its block.
fn vtable_of<'a>(
    provider: &SharedExpressionProvider<'a>,
    target: &TypeName,
    role: &str,
) -> Option<&'a VtableSpec> {
    let dispatch = provider.dispatch;
    dispatch.vtable(role, &provider.layouts.type_key(target)).or_else(|| {
        let contents = target.boxed_contents()?;
        dispatch.vtable(role, &provider.layouts.type_key(contents))
    })
}

/// REQ-CG-0012: [`lower_dynamic_call`] for a call whose value is used.
pub(super) fn lower_dynamic_value(
    provider: &mut SharedExpressionProvider<'_>,
    method: &MethodId,
    arguments: (&[Argument], &[usize]),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    lower_dynamic_call(provider, method, arguments, span, instructions)?.ok_or_else(|| {
        unsupported(span, format!("unit call `{}` cannot produce a value", method.name))
    })
}

/// REQ-CG-0012: the call `method(self: abs x, ...)` on a dynamic object `x`, as an indirect call
/// through the vtable. The first of `arguments` is the receiver, and `places` holds the parameter
/// of each. The others are passed as for every call, `ins` ones by address; the result is `None`
/// for a method without one.
pub(super) fn lower_dynamic_call(
    provider: &mut SharedExpressionProvider<'_>,
    method: &MethodId,
    (arguments, places): (&[Argument], &[usize]),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<BackendValueId>, BackendContractError> {
    let (Some((receiver, arguments)), Some((_, places))) =
        (arguments.split_first(), places.split_first())
    else {
        return Err(unsupported(span, "dynamic call has no receiver"));
    };
    let receiver = provider.lower_expression(&receiver.expression, instructions)?;
    if provider.dynamic_object_role(receiver).is_none() {
        return Err(unsupported(span, "dynamic call receiver is not a dynamic object"));
    }
    let carrier = provider.dispatch.carrier(method).ok_or_else(|| {
        let name = &method.name;
        unsupported(span, format!("no performance of the role of `{name}` takes its receiver by address, so the method has no vtable slot"))
    })?;
    let callee = resolution::lowered_callee(provider, &carrier.callee, span)?;
    let shape = ArgumentShape::of_callee(callee, places);
    let lowered = arguments::lower_arguments(provider, &shape, arguments, span, instructions)?;
    let result = callee.gives.ty.map(|ty| provider.allocate_value(ty));
    if let Some(result) = result {
        super::lowering::remember_given_value(provider, result, &callee.gives);
    }
    instructions.push(BackendInstruction::DynamicCall {
        callee: carrier.symbol.clone(),
        receiver,
        slot: carrier.slot,
        arguments: lowered.values,
        result,
        span,
    });
    loan::append_loan_writebacks(provider, lowered.writebacks, span, instructions)?;
    Ok(result)
}
