use super::super::super::{
    BackendContractError, BackendInstruction, BackendValueId, BackendValueType,
};
use super::super::constructors::lower_constructor;
use super::super::errors::{expression_kind, expression_span, unsupported, unsupported_operation};
use super::SharedExpressionProvider;
use crate::ast::Expr;
use crate::codegen::body::BackendExpressionProvider;
use crate::codegen::contract::LiteralNumber;
use crate::lexer::SourceSpan;

/// The internal error for a conditional value that reached the expression
/// lowering without being bound first (ADR-0133, REQ-CG-0009): a select would
/// compute the branch that is not taken.
const CONDITIONAL_NOT_HOISTED: &str = "internal error: a conditional value that a select cannot \
compute reached the expression lowering; it must be bound before its statement";

/// The internal error for a `?` that reached the expression lowering.
const TRY_OUTSIDE_STATEMENT: &str =
    "internal error: a `?` outside a statement reached the expression lowering";

/// The internal error for a dotted call that reached the expression lowering
/// (REQ-CG-0015): `E1152` rejects the method spelling before the analysis and the
/// registry turns a constructor spelling into `Expr::Constructor`, so neither
/// is a dotted call by now.
const DOTTED_CALL_IN_CODEGEN: &str =
    "internal error: a dotted call reached the expression lowering";

pub(super) fn lower_expression(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let value = lower_expression_kind(provider, expression, instructions)?;
    after_expression(provider, expression, value, instructions)
}

/// What follows the evaluation of `expression` to `value`: the temporaries that it read last end,
/// and what a view of it observes takes its place.
pub(super) fn after_expression(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    mut value: BackendValueId,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    // A value no binding receives is released after the expression that
    // last reads it (ADR-0125, bug #128).
    let span = expression_span(expression);
    if provider.exits.is_some_and(|exits| exits.reads_temporary(span)) {
        // The value that held the part ends below; the part is read out of it first.
        value = provider.materialize_aggregate_assignment(value, span, instructions)?;
    }
    let names_value = !matches!(expression, Expr::Borrow { .. } | Expr::Grouping { .. });
    if names_value && provider.exits.is_some_and(|exits| exits.copies_view(span)) {
        value = super::heap_blocks::copy_large_value(provider, value, span, instructions);
    }
    super::cleanup::track_temporaries(provider, span, value, instructions);
    if provider.exits.is_some_and(|exits| exits.views_contents(span)) {
        return super::boxed::contents_view(provider, value, span, instructions);
    }
    Ok(value)
}

fn lower_expression_kind(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    match expression {
        Expr::Identifier { name, span, .. } => provider
            .binding_value(name)
            .ok_or_else(|| unsupported(*span, format!("unknown scalar binding `{name}`"))),
        Expr::Integer { value, suffix, span, .. } => {
            lower_integer_literal(provider, value, suffix.as_deref(), *span, instructions)
        }
        Expr::FloatLiteral { value, suffix, span, .. } => super::literals::lower_float_literal(
            provider,
            value,
            suffix.as_deref(),
            *span,
            instructions,
        ),
        Expr::BoolLiteral { value, span, .. } => {
            lower_bool_literal(provider, *value, *span, instructions)
        }
        Expr::StringLiteral { value, span, .. } => {
            lower_string(provider, value, *span, instructions)
        }
        Expr::BufferLiteral { length, span, .. } => {
            super::literals::lower_buffer_literal(provider, length, *span, instructions)
        }
        Expr::Grouping { expression, .. } => lower_expression(provider, expression, instructions),
        Expr::Borrow { expression, span, .. } => {
            lower_borrow(provider, expression, *span, instructions)
        }
        Expr::Cast { expression, target, span, .. } => {
            if matches!(expression.as_ref(), Expr::Integer { .. }) {
                provider.lower_constant_cast(expression, target, *span, instructions)
            } else {
                provider.lower_runtime_cast(expression, target, *span, instructions)
            }
        }
        // Every accepted `?` is a statement the body lowering returns from
        // (bugs #128, #130); here it would never return (internal error).
        Expr::Try { span, .. } => Err(unsupported(*span, TRY_OUTSIDE_STATEMENT)),
        Expr::Unary { .. } => provider.lower_unary(expression, instructions),
        Expr::Binary { .. } => provider.lower_binary(expression, instructions),
        Expr::If { .. } => lower_if_expression(provider, expression, instructions),
        Expr::Call { .. } => lower_call_expression(provider, expression, instructions),
        Expr::DottedCall { span, .. } => Err(unsupported(*span, DOTTED_CALL_IN_CODEGEN)),
        Expr::Constructor { .. } => lower_constructor(provider, expression, instructions),
        Expr::StructLit { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } => {
            super::aggregate::lower_aggregate_expression(provider, expression, instructions)
        }
        _ => Err(unsupported_operation(
            expression_span(expression),
            expression_kind(expression),
            "expression is outside the scalar shared lowering contract",
        )),
    }
}

/// A call: the intrinsic `raw_slice` (REQ-CG-0021), the explicit `place`, or any other call.
fn lower_call_expression(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    if super::raw_slice::is_raw_slice_call(provider, expression) {
        return super::raw_slice::lower_raw_slice(provider, expression, instructions);
    }
    super::arena::lower_call(provider, expression, instructions)
}

/// An `if` value that a select may compute. Only an `if` of literals and
/// binding reads may be selected; any other was bound before its statement.
fn lower_if_expression(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::If { condition, span, .. } = expression else {
        unreachable!("if lowering received a non-if expression")
    };
    if !crate::codegen::select_safe::selects_safely(expression) {
        return Err(unsupported(*span, CONDITIONAL_NOT_HOISTED));
    }
    if matches!(condition.as_ref(), Expr::BoolLiteral { .. }) {
        lower_constant_if(provider, expression, instructions)
    } else {
        lower_scalar_if(provider, expression, instructions)
    }
}

fn lower_scalar_if(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::If { condition, then_branch, else_branch, span, .. } = expression else {
        unreachable!("scalar-if lowering received a non-if expression")
    };
    let Some(crate::ast::Stmt::Expression { expression: then_expression, .. }) =
        then_branch.statements.last()
    else {
        return Err(unsupported(*span, "scalar if branch requires a tail expression"));
    };
    let Some(crate::ast::IfBranch::Block(else_block)) = else_branch else {
        return Err(unsupported(*span, "scalar if requires an else block"));
    };
    let Some(crate::ast::Stmt::Expression { expression: else_expression, .. }) =
        else_block.statements.last()
    else {
        return Err(unsupported(*span, "scalar if branch requires a tail expression"));
    };
    if then_branch.statements.len() != 1 || else_block.statements.len() != 1 {
        return Err(unsupported(*span, "scalar if branches must be pure tail expressions"));
    }
    let condition = provider.lower_expression(condition, instructions)?;
    if provider.value_type(condition) != Some(BackendValueType::Bool) {
        return Err(unsupported(*span, "scalar if condition must be Bool"));
    }
    let then_value = provider.lower_expression(then_expression, instructions)?;
    let else_value = provider.lower_expression(else_expression, instructions)?;
    let Some(result_type) = provider.value_type(then_value) else {
        return Err(unsupported(*span, "scalar if then value type is unavailable"));
    };
    if provider.value_type(else_value) != Some(result_type)
        || !matches!(result_type, BackendValueType::Bool | BackendValueType::Integer { .. })
    {
        return Err(unsupported(*span, "scalar if branches must have the same scalar type"));
    }
    let result = provider.allocate();
    provider.remember_value(result, result_type);
    instructions.push(BackendInstruction::ScalarSelect {
        result,
        condition,
        then_value,
        else_value,
        ty: result_type,
        span: *span,
    });
    Ok(result)
}

fn lower_integer_literal(
    provider: &mut SharedExpressionProvider<'_>,
    value: &str,
    suffix: Option<&str>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let number = LiteralNumber::parse(value)
        .ok_or_else(|| unsupported(span, format!("invalid scalar integer literal `{value}`")))?;
    let ty = super::literals::integer_literal_type(suffix, number);
    Ok(super::literals::integer_constant(provider, ty, number, span, instructions))
}

fn lower_constant_if(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let Expr::If { condition, then_branch, else_branch, span, .. } = expression else {
        unreachable!("constant-if lowering received a non-if expression")
    };
    let selected = match condition.as_ref() {
        Expr::BoolLiteral { value: true, .. } => Some(then_branch),
        Expr::BoolLiteral { value: false, .. } => match else_branch.as_ref() {
            Some(crate::ast::IfBranch::Block(block)) => Some(block),
            Some(crate::ast::IfBranch::ElseIf(nested)) => {
                return lower_expression(provider, nested.as_ref(), instructions);
            }
            None => None,
        },
        _ => None,
    };
    let Some(crate::ast::Block { statements, .. }) = selected else {
        return Err(unsupported(*span, "constant if expression has no selected branch"));
    };
    let Some(crate::ast::Stmt::Expression { expression, .. }) = statements.last() else {
        return Err(unsupported(*span, "constant if branch requires a tail expression"));
    };
    lower_expression(provider, expression, instructions)
}

fn lower_string(
    provider: &mut SharedExpressionProvider<'_>,
    value: &str,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Pointer);
    provider.remember_nominal_type(
        result,
        crate::ast::TypeName::builtin("String", Vec::new(), None, span),
    );
    instructions.push(BackendInstruction::StringLiteral { result, value: value.to_owned(), span });
    Ok(result)
}

fn lower_bool_literal(
    provider: &mut SharedExpressionProvider<'_>,
    value: bool,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let result = provider.allocate();
    instructions.push(BackendInstruction::Constant {
        result,
        ty: BackendValueType::Bool,
        value: u64::from(value),
        span,
    });
    provider.remember_value(result, BackendValueType::Bool);
    Ok(result)
}

fn lower_borrow(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let value = lower_expression(provider, expression, instructions)?;
    match provider.value_type(value) {
        Some(BackendValueType::Unit) | None => {
            Err(unsupported(span, "borrow requires an expression with a value"))
        }
        Some(_) => Ok(value),
    }
}
