use super::super::super::{
    BackendAggregateField, BackendContractError, BackendExpressionProvider, BackendInstruction,
    BackendLayout, BackendValueId, BackendValueType,
};
use super::super::SharedExpressionProvider;
use super::super::errors::{expression_span, unsupported};
use crate::ast::{Argument, Expr, Place, TypeName};
use crate::lexer::SourceSpan;

/// The action that puts a value in an arena, unless a verb of the name is declared.
pub(super) const PLACE: &str = "place";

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
    callee == PLACE
        && provider.return_type_for(PLACE).is_none()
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
    let value_name = provider.nominal_type(value).cloned();
    let place = ArenaSpace { arena, capacity, pointer_width, span };
    if matches!(value_type, BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. }) {
        return place_stored_value(provider, &place, (value, value_type), value_name, instructions);
    }
    place_one_word(provider, &place, (value, value_type), value_name, instructions)
}

/// Empties the arena that `place` has, when `value` is an `Arena[N]()` and the place holds an
/// arena: one that moved away took its storage along.
/// REQ-CLEAN-0068
pub(super) fn refill(
    provider: &mut SharedExpressionProvider<'_>,
    (place, value): (&Place, &Expr),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<bool, BackendContractError> {
    let fresh =
        matches!(value.ungrouped(), Expr::Call { callee, .. } if callee.starts_with("Arena["));
    let holds = provider.exits.is_some_and(|exits| match place {
        Place::Binding { .. } => !exits.revives(span),
        Place::Field { .. } | Place::Index { .. } => exits.place_replacement(span).is_some(),
    });
    if !fresh || !holds {
        return Ok(false);
    }
    let place = place.to_expr();
    let arena_type = receiver_type(provider, &place)
        .ok_or_else(|| unsupported(span, "arena place has no nominal type"))?;
    let capacity = arena_capacity(&arena_type, span)?;
    let width = u32::from(pointer_width(provider, &arena_type, span)?);
    let arena = provider.lower_expression(&place, instructions)?;
    super::cleanup::empty_arena(provider, arena, (capacity, width), span, instructions);
    Ok(true)
}

/// The arena that a placement puts its value in.
struct ArenaSpace {
    arena: BackendValueId,
    capacity: u32,
    pointer_width: u8,
    span: SourceSpan,
}

impl ArenaSpace {
    /// Copies the bytes of `layout` at the address `value` into the arena; the result is their
    /// address there.
    fn place(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        value: BackendValueId,
        layout: BackendLayout,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let result = provider.allocate_value(BackendValueType::Pointer);
        instructions.push(BackendInstruction::ArenaPlace {
            result,
            arena: self.arena,
            value,
            capacity: self.capacity,
            value_layout: layout,
            alignment: layout.alignment,
            pointer_width: self.pointer_width,
            span: self.span,
        });
        result
    }
}

/// Places a struct, an array or an enum, whose value is the address of its bytes. The result is
/// the value at its address in the arena, a participant like any other: it is stored, matched and
/// handed on by its type.
/// REQ-OWN-0098
fn place_stored_value(
    provider: &mut SharedExpressionProvider<'_>,
    space: &ArenaSpace,
    (value, value_type): (BackendValueId, BackendValueType),
    value_name: Option<TypeName>,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let value_name = value_name
        .ok_or_else(|| unsupported(space.span, "arena placement value has no nominal type"))?;
    let layout = provider
        .layouts
        .layout_for(&value_name)
        .ok_or_else(|| unsupported(space.span, "arena placement value has no neutral layout"))?;
    let result = space.place(provider, value, layout, instructions);
    // The bytes of a large value are in the arena now; the block that brought them is not.
    super::cleanup::release_moved_storage(provider, value, space.span, instructions);
    provider.remember_value(result, value_type);
    provider.remember_nominal_type(result, value_name);
    Ok(result)
}

/// Places a value of one word: a scalar, or a handle such as a buffer or a box. The result is the
/// word that the arena holds.
fn place_one_word(
    provider: &mut SharedExpressionProvider<'_>,
    space: &ArenaSpace,
    (value, ty): (BackendValueId, BackendValueType),
    value_name: Option<TypeName>,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let layout = word_layout(ty, space)?;
    let held = provider.allocate_value(BackendValueType::Aggregate { layout });
    let fields = vec![BackendAggregateField { offset: 0, layout, value, ty }];
    let span = space.span;
    instructions.push(BackendInstruction::AggregateConstruct {
        result: held,
        layout,
        fields,
        span,
    });
    let base = space.place(provider, held, layout, instructions);
    let result = provider.allocate_value(ty);
    if let Some(value_name) = value_name {
        provider.remember_nominal_type(result, value_name);
    }
    instructions.push(BackendInstruction::AggregateFieldLoad {
        result,
        base,
        aggregate_layout: layout,
        offset: 0,
        field_layout: layout,
        ty,
        span,
    });
    Ok(result)
}

/// The layout of a value of one word.
fn word_layout(
    ty: BackendValueType,
    space: &ArenaSpace,
) -> Result<BackendLayout, BackendContractError> {
    let bytes = match ty {
        BackendValueType::Bool => 1,
        BackendValueType::Integer { width, .. } | BackendValueType::Float { width } => {
            u32::from(width) / 8
        }
        BackendValueType::Pointer => u32::from(space.pointer_width),
        BackendValueType::NichePointerOption { layout, .. }
        | BackendValueType::Region { layout } => return Ok(layout),
        _ => return Err(unsupported(space.span, "arena placement value has no layout")),
    };
    Ok(BackendLayout { size: bytes, alignment: bytes })
}

/// The type of the arena that `place` is called on: a binding, or a path of
/// fields and elements through an arena holder (ADR-0130). A path that enters a
/// box reads its contents (REQ-STD-0020).
fn receiver_type(provider: &SharedExpressionProvider<'_>, receiver: &Expr) -> Option<TypeName> {
    match receiver {
        Expr::Identifier { name, .. } => {
            provider.binding_value(name).and_then(|value| provider.nominal_type(value)).cloned()
        }
        Expr::FieldAccess { object, field, .. } => {
            let mut holder = receiver_type(provider, object)?;
            while let Some(contents) = holder.boxed_contents() {
                holder = contents.clone();
            }
            provider.layouts.field_for(&holder, field).map(|metadata| metadata.ty.clone())
        }
        Expr::Index { target, .. } => {
            let array = receiver_type(provider, target)?;
            array.arguments.into_iter().next()
        }
        Expr::Grouping { expression, .. } => receiver_type(provider, expression),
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
