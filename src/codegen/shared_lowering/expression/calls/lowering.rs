use super::super::super::super::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendPassingMode,
    BackendValueId, BackendValueType,
};
use super::super::super::errors::{expression_span, unsupported};
use super::super::SharedExpressionProvider;
use super::super::aggregate::{Place, lower_place};
use super::{arguments, boxed, constructors, dynamic, loan, print, resolution, runtime};
use crate::ast::{Expr, IntrinsicKind, IntrinsicVerb, TypeName, lookup_call_intrinsic};
use crate::lexer::SourceSpan;

pub(in crate::codegen::shared_lowering::expression) fn callee_for(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
    span: SourceSpan,
) -> Result<crate::codegen::SymbolIdentity, BackendContractError> {
    resolution::callee_for(provider, callee, span)
}

pub(in crate::codegen::shared_lowering::expression) fn lower_call(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::Call { callee, generic_arguments, arguments, span, .. } = expression else {
        return Err(unsupported(expression_span(expression), "call expression expected"));
    };
    if let Some(intrinsic) = resolution::intrinsic_callee(provider, callee) {
        return lower_intrinsic_verb(provider, intrinsic, expression, instructions);
    }
    if let Some(value) = super::super::layout::lower_intrinsic(
        provider,
        callee,
        generic_arguments,
        *span,
        instructions,
    )? {
        return Ok(value);
    }
    if is_scalar_copy_intrinsic(provider, callee) {
        return lower_copy_call(provider, arguments, *span, instructions);
    }
    if crate::ast::is_flush_call(callee, arguments) {
        return lower_flush_call(provider, callee, *span, instructions);
    }
    if let Some(value) =
        constructors::lower_collection_constructor(provider, expression, instructions)?
    {
        return Ok(value);
    }
    if let Some(method) = dynamic::explicit_method(callee) {
        return dynamic::lower_explicit_value(provider, method, arguments, *span, instructions);
    }
    let lowered = arguments::lower_arguments(provider, callee, arguments, *span, instructions)?;
    if let Some((symbol, result_type)) = runtime::runtime_intrinsic(callee) {
        return runtime::lower_runtime_call(
            provider,
            callee,
            symbol,
            result_type,
            lowered.values,
            *span,
            instructions,
        );
    }
    if is_print_intrinsic_call(provider, callee, expression_arguments(expression)) {
        return print::lower_print_call(
            provider,
            callee,
            expression_arguments(expression),
            lowered.values,
            *span,
            instructions,
        );
    }
    lower_user_call(provider, callee, lowered.values, lowered.writebacks, *span, instructions)
}

/// REQ-TYPE-0043: performs the action of the language that a call of `intrinsic` names.
fn lower_intrinsic_verb(
    provider: &mut SharedExpressionProvider<'_>,
    intrinsic: IntrinsicVerb,
    call: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    match intrinsic {
        IntrinsicVerb::Box => boxed::lower_box_call(provider, call, instructions),
    }
}

/// REQ-STD-0014: lowers the intrinsic `flush()` to a call of the stdout flush symbol, which
/// takes no argument.
fn lower_flush_call(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    runtime::lower_runtime_call(
        provider,
        callee,
        crate::runtime::FLUSH_STDOUT_SYMBOL,
        BackendValueType::Integer { signed: true, width: 32 },
        Vec::new(),
        span,
        instructions,
    )
}

fn is_print_intrinsic_call(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
    arguments: &[crate::ast::Argument],
) -> bool {
    if !matches!(
        lookup_call_intrinsic(callee),
        Some(
            IntrinsicKind::Print
                | IntrinsicKind::Eprint
                | IntrinsicKind::Println
                | IntrinsicKind::Eprintln
        )
    ) {
        return false;
    }
    // With a `print` or `eprint` verb in scope, such as std::io's, a call
    // without a built-in label goes to that verb, as the analyzer resolved it.
    if provider.return_types.contains_key(callee) && !crate::semantic::print_uses_label(arguments) {
        return false;
    }
    !(matches!(callee, "eprint" | "eprintln")
        && arguments.len() == 1
        && arguments[0].name.as_deref() == Some("buffer")
        && provider.return_types.contains_key(callee))
}

/// Calls the verb `callee` and yields its result. REQ-CG-0057: the call of an instance whose
/// result is a type parameter that it gives `Void` yields a value without bytes.
fn lower_user_call(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &str,
    arguments: Vec<BackendValueId>,
    writebacks: Vec<loan::LoanWriteback>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let result_type = provider.return_type_for(callee).flatten();
    let result = result_type.map(|_| provider.allocate());
    if let (Some(result), Some(result_type)) = (result, result_type) {
        provider.remember_value(result, result_type);
        remember_return_metadata(provider, result, callee);
    }
    push_call(provider, callee, (arguments, result), span, instructions)?;
    loan::append_loan_writebacks(provider, writebacks, span, instructions)?;
    Ok(result.unwrap_or_else(|| {
        let nothing = crate::ast::TypeName::builtin("Void", Vec::new(), None, span);
        provider.value_without_bytes(&nothing, span, instructions)
    }))
}

fn expression_arguments(expression: &Expr) -> &[crate::ast::Argument] {
    match expression {
        Expr::Call { arguments, .. } => arguments,
        _ => &[],
    }
}

fn is_scalar_copy_intrinsic(provider: &SharedExpressionProvider<'_>, callee: &str) -> bool {
    callee == "copy" && !provider.return_types.contains_key(callee)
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

/// Records what the result of a call of `callee` is. A large aggregate result
/// lives in the caller's return slot, which the next execution of the call
/// overwrites, so it is a place an owner copies into a heap block of its own
/// when it takes the value (REQ-CG-0026, BUG-0244).
pub(super) fn remember_return_metadata(
    provider: &mut SharedExpressionProvider<'_>,
    result: BackendValueId,
    callee: &str,
) {
    if let Some(BackendValueType::Aggregate { layout }) = provider.value_type(result)
        && layout.size >= crate::codegen::LARGE_AGGREGATE_THRESHOLD
    {
        provider.remember_aggregate_place(result);
    }
    if let Some(Some(given)) = provider.return_nominal_types.get(callee) {
        // The value of a view (`-> abs T`) is the place that it observes.
        let place = TypeName { reference_role: None, ..given.clone() };
        provider.remember_nominal_type(result, place);
    }
    if let Some(payload_types) = provider.return_payload_types.get(callee) {
        for (discriminant, payload_type) in payload_types.iter().enumerate() {
            if let Some(payload_type) = payload_type {
                provider.remember_enum_payload(result, discriminant as u32, *payload_type);
            }
        }
    }
}

/// REQ-CG-0073: whether a call of `callee` is an expression with a value. Every call is one, also
/// the call of an action of the language, but for the verb that gives nothing back and for a
/// method of a dynamic object, whose table alone knows what the method gives.
pub(in crate::codegen::shared_lowering::expression) fn makes_value(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
) -> bool {
    !matches!(provider.return_types.get(callee), Some(None))
        && dynamic::explicit_method(callee).is_none()
}

pub(in crate::codegen::shared_lowering::expression) fn lower_unit_call(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let Expr::Call { callee, arguments, span, .. } = expression else {
        return Err(unsupported(expression_span(expression), "unit call expected"));
    };
    if let Some(intrinsic) = resolution::intrinsic_callee(provider, callee) {
        return lower_intrinsic_verb(provider, intrinsic, expression, instructions).map(|_| ());
    }
    if let Some(method) = dynamic::explicit_method(callee) {
        dynamic::lower_explicit_call(provider, method, arguments, *span, instructions)?;
        return Ok(());
    }
    let lowered = arguments::lower_arguments(provider, callee, arguments, *span, instructions)?;
    push_call(provider, callee, (lowered.values, None), *span, instructions)?;
    loan::append_loan_writebacks(provider, lowered.writebacks, *span, instructions)?;
    super::super::cleanup::release_temporaries(provider, *span, instructions);
    Ok(())
}

/// Calls the function that performs `callee`. A C function reads a large value that it takes
/// over where it is and does not know its heap block, so the block is freed after the call.
/// REQ-CLEAN-0095
fn push_call(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &str,
    (arguments, result): (Vec<BackendValueId>, Option<BackendValueId>),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let symbol = provider.callee_for(callee, span)?;
    let blocks = taken_blocks(provider, callee, &arguments);
    instructions.push(BackendInstruction::Call { callee: symbol, arguments, result, span });
    for block in blocks {
        super::super::cleanup::release_heap_block(provider, block, span, instructions);
    }
    Ok(())
}

/// The `arguments` that `callee` takes over, when it is a C function.
fn taken_blocks(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
    arguments: &[BackendValueId],
) -> Vec<BackendValueId> {
    if !resolution::is_c_function(provider, callee) {
        return Vec::new();
    }
    let modes = provider.parameter_modes.get(callee).map_or(&[][..], Vec::as_slice);
    let taken = arguments.iter().zip(modes).filter(|(_, mode)| {
        matches!(
            mode,
            BackendPassingMode::Indirect { .. } | BackendPassingMode::OwnershipTransfer { .. }
        )
    });
    taken.map(|(value, _)| *value).collect()
}
