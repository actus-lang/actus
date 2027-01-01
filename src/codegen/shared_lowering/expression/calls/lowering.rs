use super::super::super::super::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendPassingMode,
    BackendValueId, BackendValueType,
};
use super::super::super::bodies::ConsoleCall;
use super::super::super::errors::{expression_span, unsupported};
use super::super::super::lowered_callees::{GivenBack, LoweredCallee};
use super::super::SharedExpressionProvider;
use super::super::aggregate::{Place, lower_place};
use super::arguments::{self, ArgumentShape, LoweredArguments};
use super::{boxed, constructors, dynamic, loan, print, resolution, runtime};
use crate::ast::{Expr, NodeId, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::{Callee, LanguageAction, ResolvedCall};

/// Lowers a call: what the record of the call names decides how, and each argument goes to the
/// parameter that the record gives it.
/// REQ-CG-0090, REQ-CG-0095
pub(in crate::codegen::shared_lowering::expression) fn lower_call(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::Call { arguments, span, id, .. } = expression else {
        return Err(unsupported(expression_span(expression), "call expression expected"));
    };
    let call = resolution::resolved_call(provider, *id, *span)?;
    match &call.callee {
        Callee::Callable(callable) => {
            let callee = resolution::lowered_callee(provider, callable, *span)?;
            let shape = ArgumentShape::of_callee(callee, &call.parameters);
            let lowered =
                arguments::lower_arguments(provider, &shape, arguments, *span, instructions)?;
            lower_user_call(provider, callee, lowered, *span, instructions)
        }
        Callee::Dynamic { method } => {
            let arguments = (arguments.as_slice(), call.parameters.as_slice());
            dynamic::lower_dynamic_value(provider, method, arguments, *span, instructions)
        }
        Callee::Bound { method, .. } => Err(bound_method(&method.name, *span)),
        Callee::Language(action) => lower_action(provider, *action, call, expression, instructions),
    }
}

/// Only a generic verb as it is written names a method of the role that bounds a type parameter,
/// and only its instances are lowered.
/// REQ-CG-0093
fn bound_method(name: &str, span: SourceSpan) -> BackendContractError {
    let message = "internal compiler error: a body that is lowered calls the method";
    unsupported(span, format!("{message} `{name}` of the role that bounds a type parameter"))
}

/// Performs `action`, the action of the language that `call`, the record of `expression`, names.
/// REQ-TYPE-0043, REQ-CG-0091
fn lower_action(
    provider: &mut SharedExpressionProvider<'_>,
    action: LanguageAction,
    call: &ResolvedCall,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::Call { generic_arguments, resolved_type, arguments, span, .. } = expression else {
        return Err(unsupported(expression_span(expression), "call expression expected"));
    };
    let (span, operands) = (*span, (arguments.as_slice(), call.parameters.as_slice()));
    match action {
        LanguageAction::SizeOf(_) | LanguageAction::AlignOf(_) => {
            let measured = generic_arguments.first();
            super::super::layout::lower_measure(provider, action, measured, span, instructions)
        }
        LanguageAction::Copy => lower_copy_call(provider, arguments, span, instructions),
        LanguageAction::MakeArray => {
            let made = constructors::made_type(resolved_type.as_ref(), span)?;
            constructors::lower_array_constructor(provider, made, span, instructions)
        }
        LanguageAction::MakeArena => {
            let made = constructors::made_type(resolved_type.as_ref(), span)?;
            super::super::arena::lower_constructor(provider, made, span, instructions)
        }
        LanguageAction::Box(contents) => {
            boxed::lower_box_call(provider, &contents, arguments, span, instructions)
        }
        LanguageAction::Place => {
            super::super::arena::lower_place(provider, operands, span, instructions)
        }
        LanguageAction::RawSlice => {
            super::super::raw_slice::lower_raw_slice(provider, operands, span, instructions)
        }
        LanguageAction::Print { stream, newline, form } => {
            let values = lower_operands(provider, operands, span, instructions)?;
            let console = ConsoleCall { stream, newline, form };
            print::lower_print_call(provider, console, values, span, instructions)
        }
        LanguageAction::Flush
        | LanguageAction::Append
        | LanguageAction::BufferLength
        | LanguageAction::Crc32
        | LanguageAction::Crc32Matches
        | LanguageAction::ValidateFixedFrame
        | LanguageAction::Drop
        | LanguageAction::EmptyArena => {
            let values = lower_operands(provider, operands, span, instructions)?;
            runtime::lower_runtime_call(provider, action, values, span, instructions)
        }
    }
}

/// The values of the operands of an action, in the order of its parameters.
fn lower_operands(
    provider: &mut SharedExpressionProvider<'_>,
    (arguments, places): (&[crate::ast::Argument], &[usize]),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Vec<BackendValueId>, BackendContractError> {
    let shape = ArgumentShape::of_action(places);
    let lowered = arguments::lower_arguments(provider, &shape, arguments, span, instructions)?;
    Ok(lowered.values)
}

/// Calls `callee` and yields its result. REQ-CG-0057: the call of an instance whose
/// result is a type parameter that it gives `Void` yields a value without bytes.
fn lower_user_call(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &LoweredCallee,
    LoweredArguments { values, writebacks }: LoweredArguments,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let result = callee.gives.ty.map(|ty| provider.allocate_value(ty));
    if let Some(result) = result {
        remember_given_value(provider, result, &callee.gives);
    }
    push_call(provider, callee, (values, result), span, instructions);
    loan::append_loan_writebacks(provider, writebacks, span, instructions)?;
    Ok(result.unwrap_or_else(|| {
        let nothing = crate::ast::TypeName::builtin("Void", Vec::new(), None, span);
        provider.value_without_bytes(&nothing, span, instructions)
    }))
}

/// REQ-COPY-0016: the copy is a value of its own on every back end.
/// REQ-CG-0005: the validated operand is lowered directly as a value, without identity arithmetic.
fn lower_copy_call(
    provider: &mut SharedExpressionProvider<'_>,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let [argument] = arguments else {
        return Err(unsupported(span, "copy requires one value"));
    };
    let source = match lower_place(provider, &argument.expression, instructions)? {
        Place::PackedArray(array) => return array.copy_out(provider, instructions),
        Place::Value(source) => source,
    };
    // A struct or a pack is stored in memory that the source and the copy
    // would share, so the copy gets storage of its own (ADR-0124). A scalar or
    // an enum is a value, and an enum is never modified in place.
    let Some(BackendValueType::Aggregate { layout }) = provider.value_type(source) else {
        return Ok(source);
    };
    let copy = provider.allocate_value(BackendValueType::Aggregate { layout });
    if let Some(type_name) = provider.nominal_type(source).cloned() {
        provider.remember_nominal_type(copy, type_name);
    }
    instructions.push(BackendInstruction::AggregateCopy {
        result: copy,
        source,
        layout,
        frame: false,
        span,
    });
    provider.remember_heap_owned_aggregate(copy, layout);
    Ok(copy)
}

/// Records what `result`, the value that a call gives back, is. A large aggregate result
/// lives in the caller's return slot, which the next execution of the call
/// overwrites, so it is a place an owner copies into a heap block of its own
/// when it takes the value (REQ-CG-0026, BUG-0244).
pub(super) fn remember_given_value(
    provider: &mut SharedExpressionProvider<'_>,
    result: BackendValueId,
    given: &GivenBack,
) {
    if let Some(BackendValueType::Aggregate { layout }) = provider.value_type(result)
        && layout.size >= crate::codegen::LARGE_AGGREGATE_THRESHOLD
    {
        provider.remember_aggregate_place(result);
    }
    if let Some(type_name) = &given.type_name {
        // The value of a view (`-> abs T`) is the place that it observes.
        let place = TypeName { reference_role: None, ..type_name.clone() };
        provider.remember_nominal_type(result, place);
    }
    for (discriminant, payload) in given.payloads.iter().enumerate() {
        if let Some(payload) = payload {
            provider.remember_enum_payload(result, discriminant as u32, *payload);
        }
    }
}

/// REQ-CG-0073: whether the call `call` is an expression with a value. Every call is one, also
/// the call of an action of the language, but for the verb that gives nothing back and for a
/// method of a dynamic object, whose table alone knows what the method gives.
pub(in crate::codegen::shared_lowering::expression) fn makes_value(
    provider: &SharedExpressionProvider<'_>,
    call: NodeId,
) -> bool {
    match provider.resolutions.and_then(|resolutions| resolutions.callee_of(call)) {
        Some(Callee::Callable(callable)) => {
            provider.callees.of(callable).is_none_or(|callee| callee.gives.ty.is_some())
        }
        Some(Callee::Dynamic { .. }) => false,
        Some(Callee::Bound { .. } | Callee::Language(_)) | None => true,
    }
}

/// Lowers a call that gives no value ([`makes_value`]), as a statement.
pub(in crate::codegen::shared_lowering::expression) fn lower_unit_call(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let Expr::Call { arguments, span, id, .. } = expression else {
        return Err(unsupported(expression_span(expression), "unit call expected"));
    };
    let call = resolution::resolved_call(provider, *id, *span)?;
    match &call.callee {
        Callee::Callable(callable) => {
            let callee = resolution::lowered_callee(provider, callable, *span)?;
            let shape = ArgumentShape::of_callee(callee, &call.parameters);
            let lowered =
                arguments::lower_arguments(provider, &shape, arguments, *span, instructions)?;
            push_call(provider, callee, (lowered.values, None), *span, instructions);
            loan::append_loan_writebacks(provider, lowered.writebacks, *span, instructions)?;
            super::super::cleanup::release_temporaries(provider, *span, instructions);
            Ok(())
        }
        Callee::Dynamic { method } => {
            let arguments = (arguments.as_slice(), call.parameters.as_slice());
            dynamic::lower_dynamic_call(provider, method, arguments, *span, instructions)
                .map(|_| ())
        }
        Callee::Bound { .. } | Callee::Language(_) => {
            lower_call(provider, expression, instructions).map(|_| ())
        }
    }
}

/// Calls the function that performs `callee`. A C function reads a large value that it takes
/// over where it is and does not know its heap block, so the block is freed after the call.
/// REQ-CLEAN-0095
fn push_call(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &LoweredCallee,
    (arguments, result): (Vec<BackendValueId>, Option<BackendValueId>),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) {
    let blocks = if callee.in_c { taken_values(callee, &arguments) } else { Vec::new() };
    let symbol = callee.symbol.clone();
    instructions.push(BackendInstruction::Call { callee: symbol, arguments, result, span });
    for block in blocks {
        super::super::cleanup::release_heap_block(provider, block, span, instructions);
    }
}

/// The `arguments` that `callee` takes over.
fn taken_values(callee: &LoweredCallee, arguments: &[BackendValueId]) -> Vec<BackendValueId> {
    let taken = arguments.iter().zip(&callee.parameters).filter(|(_, parameter)| {
        matches!(
            parameter.mode,
            BackendPassingMode::Indirect { .. } | BackendPassingMode::OwnershipTransfer { .. }
        )
    });
    taken.map(|(value, _)| *value).collect()
}
