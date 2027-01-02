//! An array field of a pack: elements that lie one beside the other in the bits of the storage.

use crate::codegen::{
    BackendContractError, BackendInstruction, BackendIntegerBinaryOp, BackendIntegerCompareOp,
    BackendLayout, BackendPackedFieldLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::errors::unsupported;
use super::super::scalar_types::backend_value_type;
use super::bits::BitRun;
use super::homes::{NewValues, UnitTypes};
use super::memory::Address;
use super::writer::FunctionWriter;

#[derive(Clone)]
pub(super) struct PackedElements {
    base: BackendValueId,
    field: BackendPackedFieldLayout,
    pub(super) capacity: u32,
    /// The array as a program holds it outside a pack, and one of its elements.
    pub(super) array: BackendLayout,
    element: BackendLayout,
    /// The place of the elements, when they lie in the storage as they do in an array of their
    /// own, at an address that is aligned for them.
    /// REQ-CG-0076
    pub(super) plain: Option<Address>,
    span: SourceSpan,
}

/// The direction in which the elements go.
enum Direction {
    OutOfThePack,
    IntoThePack,
}

impl PackedElements {
    /// The type of the number of an element.
    pub(super) const INDEX: BackendValueType =
        BackendValueType::Integer { signed: false, width: 32 };

    /// The array field `field` of the pack at `base`, which lies at `place` when its elements are
    /// whole bytes in the order of an array.
    pub(super) fn of(
        types: &UnitTypes<'_>,
        (base, field): (BackendValueId, BackendPackedFieldLayout),
        place: Option<Address>,
        span: SourceSpan,
    ) -> Result<Self, BackendContractError> {
        let array = types.layouts.layout_for(&field.ty);
        let (element, capacity) = match field.ty.arguments.as_slice() {
            [element, capacity] => {
                let stored = backend_value_type(types.layouts, element);
                let layout = types.layouts.layout_for(element);
                (layout.filter(|_| stored == Some(field.scalar_ty)), capacity.name.parse().ok())
            }
            _ => (None, None),
        };
        let layout = array.zip(element).zip(capacity);
        let ((array, element), capacity) = layout
            .ok_or_else(|| unsupported(span, "pack array field has no layout as an array"))?;
        let plain = place.filter(|place| place.alignment() >= element.alignment);
        Ok(Self { base, field, capacity, array, element, plain, span })
    }

    /// The element at `index`, an [`Self::INDEX`] below the capacity.
    /// REQ-CG-0068, REQ-CG-0075
    pub(super) fn element(
        &self,
        index: BackendValueId,
        values: &mut dyn NewValues,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BitRun {
        let field = (self.base, &self.field);
        BitRun::of_element(field, (index, self.capacity), self.span, values, instructions)
    }
}

impl FunctionWriter<'_> {
    /// The elements in an array of its own, in the frame.
    /// REQ-CG-0076
    pub(super) fn copied_out(&mut self, elements: &PackedElements) -> Address {
        let array = self.frame_slot(elements.array, elements.span);
        self.each_element(elements, array, &Direction::OutOfThePack);
        array
    }

    /// Writes the elements of the array at `array` into the bits of the field.
    /// REQ-CG-0076
    pub(super) fn copied_in(&mut self, elements: &PackedElements, array: Address) {
        self.each_element(elements, array, &Direction::IntoThePack);
    }

    /// A loop that takes each element to its place.
    fn each_element(&mut self, elements: &PackedElements, array: Address, way: &Direction) {
        let (span, index_type) = (elements.span, PackedElements::INDEX);
        let array = self.pointer(array, span);
        let number = |this: &mut Self, value| {
            this.made(index_type, |result| BackendInstruction::Constant {
                result,
                ty: index_type,
                value,
                span,
            })
        };
        let (turn, after) = (self.new_block(), self.new_block());
        let first = number(self, 0);
        self.jump(turn, vec![first], span);
        let index = self.begin(turn, &[index_type], span)[0];
        let run = elements.element(index, &mut self.values, &mut self.instructions);
        let place = ArrayElement { array, index, elements };
        match way {
            Direction::OutOfThePack => {
                let value = run.read(&mut self.values, &mut self.instructions);
                self.instructions.push(place.store(value));
            }
            Direction::IntoThePack => {
                let value = self.made(elements.field.scalar_ty, |result| place.load(result));
                run.write(&mut self.values, value, &mut self.instructions);
            }
        }
        let (one, capacity) = (number(self, 1), number(self, u64::from(elements.capacity)));
        let next = self.made(index_type, |result| BackendInstruction::IntegerBinary {
            result,
            operation: BackendIntegerBinaryOp::Add,
            left: index,
            right: one,
            ty: index_type,
            span,
        });
        let more = self.made(BackendValueType::Bool, |result| BackendInstruction::IntegerCompare {
            result,
            operation: BackendIntegerCompareOp::LessThan,
            left: next,
            right: capacity,
            signed: false,
            span,
        });
        self.branch(more, (turn, vec![next]), (after, Vec::new()), span);
        self.begin(after, &[], span);
    }
}

/// An element of an array that lies beside the pack.
struct ArrayElement<'e> {
    array: BackendValueId,
    index: BackendValueId,
    elements: &'e PackedElements,
}

impl ArrayElement<'_> {
    fn load(&self, result: BackendValueId) -> BackendInstruction {
        let Self { array, index, elements } = self;
        BackendInstruction::ArrayElementLoad {
            result,
            base: *array,
            index: *index,
            aggregate_layout: elements.array,
            element_layout: elements.element,
            element_type: elements.field.scalar_ty,
            capacity: elements.capacity,
            big_endian: false,
            span: elements.span,
        }
    }

    fn store(&self, value: BackendValueId) -> BackendInstruction {
        let Self { array, index, elements } = self;
        BackendInstruction::ArrayElementStore {
            base: *array,
            index: *index,
            aggregate_layout: elements.array,
            element_layout: elements.element,
            element_type: elements.field.scalar_ty,
            value,
            capacity: elements.capacity,
            big_endian: false,
            span: elements.span,
        }
    }
}
