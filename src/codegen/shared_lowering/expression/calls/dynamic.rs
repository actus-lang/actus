//! Calls on `abs dynamic` role objects (ADR-0017, REQ-CG-0012). A concrete
//! value given where a dynamic object is expected becomes a record of its
//! data address and the vtable of its type, and a call on a dynamic object is
//! an indirect call through the slot of the method in that vtable.

use crate::ast::{Argument, Expr};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::super::errors::unsupported;
use super::super::SharedExpressionProvider;
use super::arguments::{self, ArgumentShape};
use super::loan;

/// REQ-CG-0012: the method of a call `name(self: abs x, ...)` that the
/// analysis resolved to a `dynamic` receiver, named `method@` by
/// `name_performed_callees`.
pub(super) fn explicit_method(callee: &str) -> Option<&str> {
    super::super::super::receiver_calls::split_performance_callee(callee)
        .filter(|(_, type_key)| type_key.is_empty())
        .map(|(method, _)| method)
}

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
    let dispatch = provider.dispatch;
    let vtable = dispatch.vtable(role, &target.canonical_lookup_key()).ok_or_else(|| {
        unsupported(span, format!("`{}` has no vtable for role `{role}`", target.name))
    })?;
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

/// REQ-CG-0012: the call of `method` of `role` on the dynamic object
/// `receiver`, with `arguments` after the receiver, as an indirect call
/// through the vtable. The arguments are passed as for every call, `ins`
/// ones by address; the result is `None` for a method without one.
pub(in crate::codegen::shared_lowering::expression) fn lower_dynamic_call(
    provider: &mut SharedExpressionProvider<'_>,
    (role, method, receiver): (&str, &str, BackendValueId),
    arguments: &[Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<BackendValueId>, BackendContractError> {
    let dispatch = provider.dispatch;
    let carrier = dispatch
        .carrier(role, method)
        .ok_or_else(|| {
            unsupported(
                span,
                format!("no performance of role `{role}` takes its receiver by address, so `{method}` has no vtable slot"),
            )
        })?;
    let shape = ArgumentShape::of_callee(provider, &carrier.callee, 1);
    let lowered = arguments::lower_arguments_for(provider, &shape, arguments, span, instructions)?;
    let result_type = provider.return_type_for(&carrier.callee).flatten();
    let result = result_type.map(|ty| provider.allocate_value(ty));
    if let Some(result) = result {
        super::lowering::remember_return_metadata(provider, result, &carrier.callee);
    }
    instructions.push(BackendInstruction::DynamicCall {
        callee: carrier.symbol.clone(),
        receiver,
        slot: carrier.slot,
        arguments: lowered.values,
        result,
        span,
    });
    loan::append_scalar_loan_writebacks(provider, lowered.writebacks, span, instructions);
    Ok(result)
}

/// REQ-CG-0012: the method form `x.method(...)` on a dynamic object `x`, or
/// `None` when the receiver of the call is not one.
pub(in crate::codegen::shared_lowering::expression) fn lower_dynamic_method(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<BackendValueId>, BackendContractError> {
    let Expr::MethodCall { receiver, method, arguments, span, .. } = expression else {
        return Ok(None);
    };
    let Some((value, role)) = provider.dynamic_receiver(receiver) else { return Ok(None) };
    lower_dynamic_call(provider, (&role, method, value), arguments, *span, instructions)?
        .map(Some)
        .ok_or_else(|| unsupported(*span, "unit performance method cannot produce a value"))
}

/// REQ-CG-0012: [`lower_explicit_call`] for a call whose value is used.
pub(super) fn lower_explicit_value(
    provider: &mut SharedExpressionProvider<'_>,
    method: &str,
    arguments: &[Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    lower_explicit_call(provider, method, arguments, span, instructions)?
        .ok_or_else(|| unsupported(span, format!("unit call `{method}` cannot produce a value")))
}

/// REQ-CG-0012: the explicit form `method(self: abs x, ...)` on a dynamic
/// object `x`: its first argument is the receiver.
pub(super) fn lower_explicit_call(
    provider: &mut SharedExpressionProvider<'_>,
    method: &str,
    arguments: &[Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<BackendValueId>, BackendContractError> {
    let Some((receiver, rest)) = arguments.split_first() else {
        return Err(unsupported(span, "dynamic call has no receiver"));
    };
    let receiver_value = provider.lower_expression(&receiver.expression, instructions)?;
    let role = provider
        .dynamic_object_role(receiver_value)
        .map(str::to_owned)
        .ok_or_else(|| unsupported(span, "dynamic call receiver is not a dynamic object"))?;
    lower_dynamic_call(provider, (&role, method, receiver_value), rest, span, instructions)
}
