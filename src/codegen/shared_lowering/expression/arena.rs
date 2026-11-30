use super::super::super::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendValueId,
    BackendValueType,
};
use super::super::SharedExpressionProvider;
use super::super::errors::{expression_span, unsupported};
use crate::ast::{Argument, Expr, TypeName};
use crate::lexer::SourceSpan;

pub(super) fn lower_constructor(
    provider: &mut SharedExpressionProvider<'_>,
    type_name: &TypeName,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let capacity = arena_capacity(type_name, span)?;
    let pointer_width = pointer_width(provider, type_name, span)?;
    let result = provider.allocate();
    provider.remember_value(result, BackendValueType::Pointer);
    provider.remember_nominal_type(result, type_name.clone());
    instructions.push(BackendInstruction::ArenaConstruct { result, capacity, pointer_width, span });
    Ok(result)
}

pub(super) fn is_place_call(provider: &SharedExpressionProvider<'_>, expression: &Expr) -> bool {
    let Expr::MethodCall { receiver, method, .. } = expression else {
        return false;
    };
    method == "place"
        && receiver_type(provider, receiver).is_some_and(|type_name| type_name.name == "Arena")
}

/// REQ-OWN-0081: a call, which is the explicit placement `place(arena: ins a,
/// value: v)` when it is one, and an ordinary call otherwise.
pub(super) fn lower_call(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    if is_explicit_place_call(provider, expression) {
        return lower_place(provider, expression, instructions);
    }
    super::calls::lower_call(provider, expression, instructions)
}

/// REQ-OWN-0081: the explicit form `place(arena: ins a, value: v)`, unless a
/// verb of that name is declared; it is lowered as `a.place(value: v)` is.
pub(super) fn is_explicit_place_call(
    provider: &SharedExpressionProvider<'_>,
    expression: &Expr,
) -> bool {
    let Expr::Call { callee, arguments, .. } = expression else {
        return false;
    };
    callee == "place"
        && provider.return_type_for("place").is_none()
        && explicit_place_operands(arguments).is_some_and(|(arena, _)| {
            receiver_type(provider, arena).is_some_and(|type_name| type_name.name == "Arena")
        })
}

/// The arena and the value of an explicit `place`, by label or by position.
fn explicit_place_operands(arguments: &[Argument]) -> Option<(&Expr, &Expr)> {
    let by_label = |label: &str| {
        arguments
            .iter()
            .find(|argument| argument.name.as_deref() == Some(label))
            .map(|argument| &argument.expression)
    };
    match arguments {
        [first, second] if first.name.is_none() && second.name.is_none() => {
            Some((&first.expression, &second.expression))
        }
        _ => Some((by_label("arena")?, by_label("value")?)),
    }
}

/// REQ-OWN-0081: lowers both spellings of the placement, `a.place(value: v)`
/// and `place(arena: ins a, value: v)`, through one path.
pub(super) fn lower_place(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    match expression {
        Expr::MethodCall { receiver, arguments, span, .. } => {
            let [argument] = arguments.as_slice() else {
                return Err(unsupported(*span, "arena.place requires exactly one value"));
            };
            lower_placement(provider, receiver, &argument.expression, *span, instructions)
        }
        Expr::Call { arguments, span, .. } => {
            let (arena, value) = explicit_place_operands(arguments)
                .ok_or_else(|| unsupported(*span, "place requires an arena and a value"))?;
            lower_placement(provider, arena, value, *span, instructions)
        }
        _ => Err(unsupported(expression_span(expression), "arena placement expected")),
    }
}

fn lower_placement(
    provider: &mut SharedExpressionProvider<'_>,
    receiver: &Expr,
    placed: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let arena_type = receiver_type(provider, receiver)
        .ok_or_else(|| unsupported(span, "arena receiver has no nominal type"))?;
    let capacity = arena_capacity(&arena_type, span)?;
    let pointer_width = pointer_width(provider, &arena_type, span)?;
    let arena = provider.lower_expression(receiver, instructions)?;
    let value = provider.lower_expression(placed, instructions)?;
    let value_type = provider
        .value_type(value)
        .ok_or_else(|| unsupported(span, "arena placement value has no backend type"))?;
    let value_name = provider
        .nominal_type(value)
        .cloned()
        .ok_or_else(|| unsupported(span, "arena placement value has no nominal type"))?;
    let value_layout = provider
        .layouts
        .layout_for(&value_name)
        .ok_or_else(|| unsupported(span, "arena placement value has no neutral layout"))?;
    if !matches!(value_type, BackendValueType::Aggregate { .. }) {
        return Err(unsupported(
            span,
            "arena.place currently requires a fixed-size aggregate value",
        ));
    }
    let result = provider.allocate();
    // Arena placement returns an address into the arena. The placed value's
    // nominal type is retained separately for field resolution, while the
    // backend value itself is a pointer and must be stored as one when it is
    // embedded in another aggregate.
    provider.remember_value(result, BackendValueType::Pointer);
    provider.remember_nominal_type(result, value_name);
    instructions.push(BackendInstruction::ArenaPlace {
        result,
        arena,
        value,
        capacity,
        value_layout,
        alignment: value_layout.alignment,
        pointer_width,
        span,
    });
    Ok(result)
}

/// The type of the arena that `place` is called on: a binding, or a field
/// path through an arena holder (ADR-0130).
fn receiver_type(provider: &SharedExpressionProvider<'_>, receiver: &Expr) -> Option<TypeName> {
    match receiver {
        Expr::Identifier { name, .. } => {
            provider.binding_value(name).and_then(|value| provider.nominal_type(value)).cloned()
        }
        Expr::FieldAccess { object, field, .. } => {
            let holder = receiver_type(provider, object)?;
            provider.layouts.field_for(&holder, field).map(|metadata| metadata.ty.clone())
        }
        _ => None,
    }
}

fn arena_capacity(type_name: &TypeName, span: SourceSpan) -> Result<u32, BackendContractError> {
    if type_name.name != "Arena" || type_name.arguments.len() != 1 {
        return Err(unsupported(span, "arena type requires one concrete capacity"));
    }
    let capacity = type_name.arguments[0]
        .name
        .parse::<u32>()
        .map_err(|_| unsupported(span, "arena capacity is not concrete"))?;
    if capacity == 0 {
        return Err(unsupported(span, "arena capacity must be non-zero"));
    }
    Ok(capacity)
}

fn pointer_width(
    provider: &SharedExpressionProvider<'_>,
    type_name: &TypeName,
    span: SourceSpan,
) -> Result<u8, BackendContractError> {
    let layout = provider
        .layouts
        .layout_for(type_name)
        .ok_or_else(|| unsupported(span, "arena has no neutral pointer layout"))?;
    u8::try_from(layout.size)
        .ok()
        .filter(|width| matches!(width, 4 | 8))
        .ok_or_else(|| unsupported(span, "arena pointer width must be 32 or 64 bits"))
}
