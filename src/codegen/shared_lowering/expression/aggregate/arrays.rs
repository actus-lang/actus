use crate::ast::{Expr, TypeName};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendLayout,
    BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::super::SharedExpressionProvider;
use super::super::super::errors::unsupported;
use super::super::super::scalar_types::slot_types;
use super::super::heap_blocks::read_view_header;
use super::fields::{Place, lower_place};
use crate::codegen::shared_lowering::bodies::BitRun;

/// The element that an index names, in the collection that holds it.
pub(in crate::codegen::shared_lowering::expression) enum ElementPlace {
    /// The byte `index` of the buffer `base`.
    Buffer {
        base: BackendValueId,
        index: BackendValueId,
    },
    Array(ArrayElementLocation),
    /// The element of an array field of a pack.
    Pack(BitRun, TypeName),
}

/// The element `index` of `collection`; the index is computed after the collection, once.
pub(in crate::codegen::shared_lowering::expression) fn lower_element_place(
    provider: &mut SharedExpressionProvider<'_>,
    (collection, index): (&Expr, &Expr),
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<ElementPlace, BackendContractError> {
    let base = match lower_place(provider, collection, instructions)? {
        Place::PackedArray(array) => {
            let index = provider.lower_expression(index, instructions)?;
            let element = array.element(provider, index, instructions)?;
            return Ok(ElementPlace::Pack(element, array.element_type_name().clone()));
        }
        Place::Value(base) => {
            super::super::boxed::contents_place(provider, base, span, instructions)?
        }
    };
    let index = provider.lower_expression(index, instructions)?;
    if provider.nominal_type(base).is_some_and(|type_name| type_name.name == "Buffer") {
        return Ok(ElementPlace::Buffer { base, index });
    }
    lower_array_element_location(provider, base, index, span, instructions).map(ElementPlace::Array)
}

impl ElementPlace {
    /// The type of the numbers that an element of an array takes; a buffer converts its own.
    pub(in crate::codegen::shared_lowering::expression) fn element_type(
        &self,
    ) -> Option<BackendValueType> {
        match self {
            Self::Buffer { .. } => None,
            Self::Array(location) => Some(location.value_type),
            Self::Pack(run, _) => Some(run.ty()),
        }
    }

    pub(in crate::codegen::shared_lowering::expression) fn read(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        match self {
            Self::Buffer { base, index } => super::super::buffer::lower_buffer_element_from_base(
                provider,
                *base,
                *index,
                span,
                instructions,
            ),
            Self::Array(location) => Ok(location.load(provider, span, instructions)),
            Self::Pack(run, type_name) => {
                let value = run.read(provider, instructions);
                provider.remember_nominal_type(value, type_name.clone());
                Ok(value)
            }
        }
    }

    /// Writes `value`, which is of the type of the element.
    pub(in crate::codegen::shared_lowering::expression) fn write(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        value: BackendValueId,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        match self {
            Self::Buffer { base, index } => {
                return super::super::buffer::lower_buffer_element_store(
                    provider,
                    *base,
                    *index,
                    value,
                    span,
                    instructions,
                );
            }
            Self::Array(location) => instructions.push(BackendInstruction::ArrayElementStore {
                base: location.base,
                index: location.index,
                aggregate_layout: location.aggregate_layout,
                element_layout: location.element_layout,
                element_type: location.stored_type,
                value,
                capacity: location.capacity,
                big_endian: false,
                span,
            }),
            Self::Pack(run, _) => run.write(provider, value, instructions),
        }
        Ok(())
    }
}

pub(super) fn lower_array_element(
    provider: &mut SharedExpressionProvider<'_>,
    collection: &Expr,
    index: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let place = lower_element_place(provider, (collection, index), span, instructions)?;
    place.read(provider, span, instructions)
}

pub(super) fn lower_array_element_assignment(
    provider: &mut SharedExpressionProvider<'_>,
    collection: &Expr,
    index: &Expr,
    value: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    let place = lower_element_place(provider, (collection, index), span, instructions)?;
    let element_type = place.element_type();
    let value = super::super::state::coerce_value_to_type(
        provider,
        value,
        element_type,
        span,
        instructions,
    )?;
    if element_type.is_some() && provider.value_type(value) != element_type {
        return Err(unsupported(span, "array element assignment type mismatch"));
    }
    if let ElementPlace::Array(location) = &place {
        release_replaced_element(provider, location, span, instructions);
    }
    place.write(provider, value, span, instructions)?;
    let holds_aggregate = |place: &ArrayElementLocation| {
        matches!(place.stored_type, BackendValueType::Aggregate { .. })
    };
    if matches!(&place, ElementPlace::Array(location) if holds_aggregate(location)) {
        super::super::cleanup::release_moved_storage(provider, value, span, instructions);
    }
    Ok(())
}

/// Releases the element an assignment replaces, after the new value was
/// evaluated and before it is stored (ADR-0125): the old element is loaded
/// and released by the analyzer's list for the assignment at `span`. An
/// assignment without a list loads nothing.
fn release_replaced_element(
    provider: &mut SharedExpressionProvider<'_>,
    location: &ArrayElementLocation,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) {
    if provider.exits.and_then(|exits| exits.place_replacement(span)).is_none() {
        return;
    }
    let old = location.load(provider, span, instructions);
    super::super::cleanup::emit_place_replacement(provider, span, old, instructions);
}

pub(in crate::codegen::shared_lowering::expression) struct ArrayElementLocation {
    base: BackendValueId,
    index: BackendValueId,
    aggregate_layout: BackendLayout,
    element_layout: BackendLayout,
    element_type_name: TypeName,
    /// What the element stores, and what its value is when it is read ([`slot_types`]).
    stored_type: BackendValueType,
    value_type: BackendValueType,
    capacity: u32,
}

impl ArrayElementLocation {
    /// The value of the element. A view that the element holds is the place that it observes, as
    /// for a field and a payload, and that place is no part of the array.
    /// REQ-CG-0088
    fn load(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let result = provider.allocate_value(self.stored_type);
        instructions.push(BackendInstruction::ArrayElementLoad {
            result,
            base: self.base,
            index: self.index,
            aggregate_layout: self.aggregate_layout,
            element_layout: self.element_layout,
            element_type: self.stored_type,
            capacity: self.capacity,
            big_endian: false,
            span,
        });
        let is_view = self.element_type_name.reference_role.is_some();
        let result = match self.stored_type {
            BackendValueType::Aggregate { layout } if is_view => {
                read_view_header(provider, result, layout, span, instructions)
            }
            _ => {
                provider.remember_value(result, self.value_type);
                result
            }
        };
        provider.remember_nominal_type(result, self.element_type_name.clone());
        let is_aggregate = matches!(
            self.value_type,
            BackendValueType::Aggregate { .. } | BackendValueType::Enum { .. }
        );
        if is_aggregate && !is_view {
            provider.remember_aggregate_place(result);
        }
        result
    }
}

/// REQ-CG-0003, REQ-CG-0006, REQ-CG-0068: the index is checked against the declared capacity and the address
/// uses the declared element layout.
/// REQ-CG-0004: the declared capacity, element type and layout are kept.
fn lower_array_element_location(
    provider: &mut SharedExpressionProvider<'_>,
    base: BackendValueId,
    index: BackendValueId,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<ArrayElementLocation, BackendContractError> {
    let (type_name, element_type_name, capacity) = array_metadata(provider, base, span)?;
    let aggregate_layout = provider
        .layouts
        .layout_for(&type_name)
        .ok_or_else(|| unsupported(span, "array base has no neutral layout"))?;
    let element_layout = provider
        .layouts
        .element_layout_for(&element_type_name)
        .ok_or_else(|| unsupported(span, "array element has no neutral layout"))?;
    let (stored_type, value_type) = slot_types(provider.layouts, &element_type_name, false)
        .ok_or_else(|| unsupported(span, "array element has no backend type"))?;
    validate_array_layouts(aggregate_layout, element_layout, capacity, span)?;
    let Some(BackendValueType::Integer { signed, .. }) = provider.value_type(index) else {
        return Err(unsupported(span, "array index must be an integer"));
    };
    instructions.push(BackendInstruction::TrapIfArrayIndexOutOfBounds {
        index,
        signed,
        capacity,
        reason: "fixed-array index is outside the declared capacity".to_owned(),
        span,
    });
    Ok(ArrayElementLocation {
        base,
        index,
        aggregate_layout,
        element_layout,
        element_type_name,
        stored_type,
        value_type,
        capacity,
    })
}

/// The number of the elements of the array that `collection` names. A loop needs nothing else, so
/// an array whose elements are bits of a pack is no value here.
/// REQ-CG-0076
pub(in crate::codegen::shared_lowering::expression) fn lower_array_capacity(
    provider: &mut SharedExpressionProvider<'_>,
    collection: &Expr,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<u32, BackendContractError> {
    let value = match lower_place(provider, collection, instructions)? {
        Place::Value(value) => value,
        Place::PackedArray(array) => return Ok(array.capacity()),
    };
    let Some(type_name) = provider.nominal_type(value) else {
        return Err(unsupported(span, "array loop collection has no nominal type"));
    };
    // A box of an array has the index space of its contents.
    let type_name = type_name.boxed_contents().unwrap_or(type_name);
    if type_name.name != "Array" || type_name.arguments.len() != 2 {
        return Err(unsupported(span, "array loop requires a fixed array collection"));
    }
    let capacity = type_name.arguments[1].name.parse();
    capacity.map_err(|_| unsupported(span, "array capacity is not a concrete integer"))
}

fn validate_array_layouts(
    aggregate_layout: BackendLayout,
    element_layout: BackendLayout,
    capacity: u32,
    span: SourceSpan,
) -> Result<(), BackendContractError> {
    if u64::from(element_layout.size) * u64::from(capacity) != u64::from(aggregate_layout.size) {
        return Err(unsupported(span, "array element layout does not match capacity"));
    }
    Ok(())
}

fn array_metadata(
    provider: &SharedExpressionProvider<'_>,
    base: BackendValueId,
    span: SourceSpan,
) -> Result<(TypeName, TypeName, u32), BackendContractError> {
    let type_name = provider
        .nominal_type(base)
        .cloned()
        .ok_or_else(|| unsupported(span, "array base has no nominal type"))?;
    if type_name.name != "Array" || type_name.arguments.len() != 2 {
        return Err(unsupported(
            span,
            format!("array element access requires a fixed array (found `{}`)", type_name.name),
        ));
    }
    let capacity = type_name.arguments[1]
        .name
        .parse::<u32>()
        .map_err(|_| unsupported(span, "array capacity is not a concrete integer"))?;
    Ok((type_name.clone(), type_name.arguments[0].clone(), capacity))
}
