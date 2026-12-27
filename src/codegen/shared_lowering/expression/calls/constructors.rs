use crate::ast::{Expr, TypeName};
use crate::codegen::{BackendContractError, BackendInstruction, BackendValueId, BackendValueType};
use crate::lexer::SourceSpan;

use super::super::SharedExpressionProvider;

pub(super) fn lower_array_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    validate_array_constructor(type_name, span)?;
    let capacity = parse_capacity(type_name, span)?;
    let element = &type_name.arguments[0];
    let element_layout = provider.layouts.element_layout_for(element).ok_or_else(|| {
        super::super::super::errors::unsupported(span, "array element has no neutral layout")
    })?;
    let size = element_layout.size.checked_mul(capacity).ok_or_else(|| {
        super::super::super::errors::unsupported(span, "array layout size overflow")
    })?;
    let layout = provider.layouts.layout_for(type_name).ok_or_else(|| {
        super::super::super::errors::unsupported(span, "array has no neutral layout")
    })?;
    if size != layout.size {
        return Err(super::super::super::errors::unsupported(
            span,
            "array layout does not match capacity",
        ));
    }
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Aggregate { layout });
    provider.remember_nominal_type(result, type_name.clone());
    instructions.push(BackendInstruction::AggregateConstruct {
        result,
        layout,
        fields: Vec::new(),
        span,
    });
    provider.remember_heap_owned_aggregate(result, layout);
    Ok(result)
}

fn validate_array_constructor(
    type_name: &TypeName,
    span: SourceSpan,
) -> Result<(), BackendContractError> {
    if type_name.name != "Array" || type_name.arguments.len() != 2 {
        return Err(super::super::super::errors::unsupported(
            span,
            "fixed-array constructor requires Array[T, N]",
        ));
    }
    Ok(())
}

fn parse_capacity(type_name: &TypeName, span: SourceSpan) -> Result<u32, BackendContractError> {
    let capacity = type_name.arguments[1].name.parse::<u32>().map_err(|_| {
        super::super::super::errors::unsupported(span, "array capacity is not concrete")
    })?;
    if capacity == 0 {
        return Err(super::super::super::errors::unsupported(
            span,
            "fixed-array capacity must be non-zero",
        ));
    }
    Ok(capacity)
}

/// The constructor call `Array[...]()` or `Arena[...]()`, which has no
/// arguments and the type the analysis resolved; `None` for any other call.
pub(super) fn lower_collection_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<Option<BackendValueId>, BackendContractError> {
    let Expr::Call { callee, resolved_type, arguments, span, .. } = expression else {
        return Ok(None);
    };
    let array = callee.starts_with("Array[");
    if !arguments.is_empty() || !(array || callee.starts_with("Arena[")) {
        return Ok(None);
    }
    let kind = if array { "array" } else { "arena" };
    let type_name = resolved_type.as_ref().ok_or_else(|| {
        super::super::super::errors::unsupported(
            *span,
            format!("{kind} constructor reached codegen without a resolved type"),
        )
    })?;
    if array {
        lower_array_constructor(provider, type_name, *span, instructions).map(Some)
    } else {
        super::super::arena::lower_constructor(provider, type_name, *span, instructions).map(Some)
    }
}
