//! Values in memory: words that are read and written, and bytes that go from one place to another.

use crate::codegen::{
    BackendContractError, BackendInstruction, BackendLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::errors::unsupported;
use super::writer::FunctionWriter;

/// `size` bytes in the storage at `base`.
#[derive(Clone, Copy)]
pub(super) struct Address {
    base: BackendValueId,
    /// What lies at `base`.
    storage: BackendLayout,
    offset: u32,
    size: u32,
}

impl Address {
    /// The whole storage at `base`.
    pub(super) fn of(base: BackendValueId, storage: BackendLayout) -> Self {
        Self { base, storage, offset: 0, size: storage.size }
    }

    /// The part of `layout` at `offset`; `None` when the place does not hold it.
    pub(super) fn part(self, offset: u32, layout: BackendLayout) -> Option<Self> {
        let end = offset.checked_add(layout.size)?;
        (end <= self.size).then_some(Self {
            offset: self.offset + offset,
            size: layout.size,
            ..self
        })
    }

    pub(super) fn size(self) -> u32 {
        self.size
    }

    /// The alignment that the address has at least. In a struct without padding it can be smaller
    /// than the one of the type of the value.
    pub(super) fn alignment(self) -> u32 {
        let place = 1 << self.offset.trailing_zeros().min(31);
        self.storage.alignment.min(place)
    }

    /// The layout of an access of `layout` at this address.
    fn access(self, layout: BackendLayout) -> BackendLayout {
        BackendLayout { alignment: layout.alignment.min(self.alignment()), ..layout }
    }

    /// The storage around the access. Nothing is taken from its alignment.
    fn extent(self) -> BackendLayout {
        BackendLayout { alignment: 1, ..self.storage }
    }
}

impl FunctionWriter<'_> {
    /// The address as a value.
    pub(super) fn pointer(&mut self, address: Address, span: SourceSpan) -> BackendValueId {
        let Address { base, offset, size, .. } = address;
        if offset == 0 {
            return base;
        }
        let layout = address.access(BackendLayout { size, alignment: 1 });
        self.made(BackendValueType::Pointer, |result| BackendInstruction::AggregateFieldLoad {
            result,
            base,
            aggregate_layout: address.extent(),
            offset,
            field_layout: layout,
            ty: BackendValueType::Aggregate { layout },
            span,
        })
    }

    /// The word of the type `ty` at `address`.
    pub(super) fn load(
        &mut self,
        address: Address,
        (ty, layout): (BackendValueType, BackendLayout),
        span: SourceSpan,
    ) -> BackendValueId {
        self.made(ty, |result| BackendInstruction::AggregateFieldLoad {
            result,
            base: address.base,
            aggregate_layout: address.extent(),
            offset: address.offset,
            field_layout: address.access(layout),
            ty,
            span,
        })
    }

    /// Writes the word `value` at `address`.
    pub(super) fn store(
        &mut self,
        address: Address,
        (value, layout): (BackendValueId, BackendLayout),
        span: SourceSpan,
    ) {
        let ty = self.values.ty(value);
        self.instructions.push(BackendInstruction::AggregateFieldStore {
            base: address.base,
            aggregate_layout: address.extent(),
            offset: address.offset,
            field_layout: address.access(layout),
            value,
            ty,
            span,
        });
    }

    /// The bytes at `source` lie at `target` too.
    /// REQ-CG-0064
    pub(super) fn copy(
        &mut self,
        target: Address,
        source: Address,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        if target.size != source.size {
            return Err(unsupported(span, "internal error: a value in a place of another size"));
        }
        if source.size > 0 {
            let alignment = target.alignment().min(source.alignment());
            let (destination, source) = (self.pointer(target, span), self.pointer(source, span));
            let size = target.size;
            self.instructions.push(BackendInstruction::MemoryCopy {
                destination,
                source,
                size,
                alignment,
                span,
            });
        }
        Ok(())
    }

    /// Every byte at `address` is zero.
    /// REQ-CG-0123
    pub(super) fn zero(&mut self, address: Address, span: SourceSpan) {
        if address.size > 0 {
            let (size, alignment) = (address.size, address.alignment());
            let address = self.pointer(address, span);
            self.instructions.push(BackendInstruction::StorageZero {
                address,
                size,
                alignment,
                span,
            });
        }
    }

    /// A place of `layout` that is there until the function returns.
    /// REQ-CG-0121
    pub(super) fn frame_slot(&mut self, layout: BackendLayout, span: SourceSpan) -> Address {
        let result = self.values.allocate(BackendValueType::Pointer);
        self.frame.push(BackendInstruction::FrameSlot { result, layout, span });
        Address::of(result, layout)
    }
}
