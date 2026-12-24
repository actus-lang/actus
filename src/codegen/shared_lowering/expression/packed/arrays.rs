//! An array field of a pack: elements that lie one beside the other in the bits of the storage.

use super::super::SharedExpressionProvider;
use super::bits::{BitRun, Position, cast};
use crate::ast::TypeName;
use crate::codegen::BackendExpressionProvider;
use crate::codegen::shared_lowering::errors::unsupported;
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendIntegerBinaryOp, BackendLayout,
    BackendPackedFieldLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

/// The array field of the pack at `base`.
pub(in crate::codegen::shared_lowering::expression) struct PackedArray {
    base: BackendValueId,
    pack: TypeName,
    name: String,
    field: BackendPackedFieldLayout,
    capacity: u32,
    span: SourceSpan,
}

/// How a program outside a pack holds the elements of an array field.
struct ArrayLayout {
    array: BackendLayout,
    element: BackendLayout,
}

const INDEX: BackendValueType = BackendValueType::Integer { signed: false, width: 32 };

impl PackedArray {
    /// The field `name` of the value `base`, when that is a pack and the field is an array.
    pub(in crate::codegen::shared_lowering::expression) fn of(
        provider: &SharedExpressionProvider<'_>,
        base: BackendValueId,
        name: &str,
        span: SourceSpan,
    ) -> Option<Self> {
        let pack = provider.nominal_type(base)?;
        let field = provider.layouts.packed_field_for(pack, name)?;
        let capacity = match field.ty.arguments.as_slice() {
            [_, capacity] if field.ty.name == "Array" => capacity.name.parse().ok()?,
            _ => return None,
        };
        Some(Self { base, pack: pack.clone(), name: name.to_owned(), field, capacity, span })
    }

    pub(in crate::codegen::shared_lowering::expression) const fn capacity(&self) -> u32 {
        self.capacity
    }

    /// The storage of the elements as an array in memory, when they lie as in one.
    pub(in crate::codegen::shared_lowering::expression) fn place(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        super::super::aggregate::read_field(
            provider,
            self.base,
            &self.name,
            self.span,
            instructions,
        )
    }

    pub(in crate::codegen::shared_lowering::expression) fn element_type_name(&self) -> &TypeName {
        &self.field.ty.arguments[0]
    }

    /// The element at `index`, which the program stops at when it is outside the capacity. In
    /// `layout big` the first element has the highest bits, so the elements follow one another
    /// in the storage as the bytes of a number do.
    /// REQ-CG-0068, REQ-CG-0075
    pub(in crate::codegen::shared_lowering::expression) fn element(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        index: BackendValueId,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BitRun, BackendContractError> {
        let span = self.span;
        let index_type = provider.value_type(index);
        let Some(index_type @ BackendValueType::Integer { signed, .. }) = index_type else {
            return Err(unsupported(span, "array index must be an integer"));
        };
        instructions.push(BackendInstruction::TrapIfArrayIndexOutOfBounds {
            index,
            signed,
            capacity: self.capacity,
            reason: "pack array index is outside the declared capacity".to_owned(),
            span,
        });
        let index = cast(provider, index, (index_type, INDEX), span, instructions);
        Ok(self.element_within(provider, index, instructions))
    }

    /// The element at `index`, a `u32` below the capacity.
    fn element_within(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        index: BackendValueId,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BitRun {
        let (span, width) = (self.span, u32::from(self.field.width));
        let mut constant = |provider: &mut SharedExpressionProvider<'_>, value: u32| {
            let (result, value) = (provider.allocate_value(INDEX), u64::from(value));
            instructions.push(BackendInstruction::Constant { result, ty: INDEX, value, span });
            result
        };
        let first = u32::from(self.field.bit_offset);
        let (stride, start, step) = if self.field.big_endian {
            let highest = first + (self.capacity - 1) * width;
            (width, highest, BackendIntegerBinaryOp::Subtract)
        } else {
            (width, first, BackendIntegerBinaryOp::Add)
        };
        let (stride, start) = (constant(provider, stride), constant(provider, start));
        let [distance, position] = [(); 2].map(|()| provider.allocate_value(INDEX));
        let binary = |result, operation, left, right| BackendInstruction::IntegerBinary {
            result,
            operation,
            left,
            right,
            ty: INDEX,
            span,
        };
        instructions.extend([
            binary(distance, BackendIntegerBinaryOp::Multiply, index, stride),
            binary(position, step, start, distance),
        ]);
        let shift = width.is_multiple_of(8).then_some(first % 8);
        BitRun {
            base: self.base,
            storage: self.field.storage,
            big_endian: self.field.big_endian,
            position: Position::Computed(position, shift),
            width: self.field.width,
            ty: self.field.scalar_ty,
            span,
        }
    }

    /// Whether the elements lie in the storage as they do in an array of their own, at an address
    /// that is aligned for them, so that a place of the storage is such an array.
    /// REQ-CG-0076
    pub(in crate::codegen::shared_lowering::expression) fn is_plain(
        &self,
        provider: &SharedExpressionProvider<'_>,
    ) -> bool {
        let place = provider.layouts.field_for(&self.pack, &self.name);
        let element = provider.layouts.layout_for(self.element_type_name());
        place.zip(element).is_some_and(|(place, element)| {
            self.field.storage.alignment >= element.alignment
                && place.offset.is_multiple_of(element.alignment)
        })
    }

    /// The elements in an array of its own, in the frame of the verb.
    /// REQ-CG-0076
    pub(in crate::codegen::shared_lowering::expression) fn copy_out(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let layout = self.layout(provider)?;
        let copy = provider.allocate_value(BackendValueType::Aggregate { layout: layout.array });
        provider.remember_nominal_type(copy, self.field.ty.clone());
        instructions.push(BackendInstruction::AggregateConstruct {
            result: copy,
            layout: layout.array,
            fields: Vec::new(),
            span: self.span,
        });
        self.each_element(provider, copy, &layout, instructions, |provider, index, run, steps| {
            let value = run.read(provider, steps);
            steps.push(BackendInstruction::ArrayElementStore {
                base: copy,
                index,
                aggregate_layout: layout.array,
                element_layout: layout.element,
                element_type: self.field.scalar_ty,
                value,
                capacity: self.capacity,
                big_endian: false,
                span: self.span,
            });
        });
        Ok(copy)
    }

    /// Writes the elements of the array at `source` into the bits of the field.
    /// REQ-CG-0076
    pub(in crate::codegen::shared_lowering::expression) fn copy_in(
        &self,
        provider: &mut SharedExpressionProvider<'_>,
        source: BackendValueId,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let layout = self.layout(provider)?;
        self.each_element(
            provider,
            source,
            &layout,
            instructions,
            |provider, index, run, steps| {
                let value = provider.allocate_value(self.field.scalar_ty);
                steps.push(BackendInstruction::ArrayElementLoad {
                    result: value,
                    base: source,
                    index,
                    aggregate_layout: layout.array,
                    element_layout: layout.element,
                    element_type: self.field.scalar_ty,
                    capacity: self.capacity,
                    big_endian: false,
                    span: self.span,
                });
                run.write(provider, value, steps);
            },
        );
        Ok(())
    }

    fn layout(
        &self,
        provider: &SharedExpressionProvider<'_>,
    ) -> Result<ArrayLayout, BackendContractError> {
        let array = provider.layouts.layout_for(&self.field.ty);
        let element = provider.layouts.layout_for(self.element_type_name());
        array
            .zip(element)
            .map(|(array, element)| ArrayLayout { array, element })
            .ok_or_else(|| unsupported(self.span, "pack array field has no layout as an array"))
    }

    /// Runs what `act` emits for each index and the element of the field at it.
    fn each_element<'p>(
        &self,
        provider: &mut SharedExpressionProvider<'p>,
        array: BackendValueId,
        layout: &ArrayLayout,
        instructions: &mut Vec<BackendInstruction>,
        act: impl FnOnce(
            &mut SharedExpressionProvider<'p>,
            BackendValueId,
            BitRun,
            &mut Vec<BackendInstruction>,
        ),
    ) {
        let index = provider.allocate_value(INDEX);
        let element = provider.allocate_value(BackendValueType::Pointer);
        let mut steps = Vec::new();
        let run = self.element_within(provider, index, &mut steps);
        act(provider, index, run, &mut steps);
        instructions.push(BackendInstruction::EachElement {
            condition: None,
            base: array,
            offset: 0,
            count: self.capacity,
            element_layout: layout.element,
            index,
            element,
            steps,
            span: self.span,
        });
    }
}
