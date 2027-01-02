//! Buffers: new ones, their bytes, and views of a range of them.

use crate::ast::HeldType;
use crate::codegen::signature::view_header_layout;
use crate::codegen::{
    BackendContractError, BackendInstruction, BackendLayout, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::runtime as rt;

use super::super::errors::unsupported;
use super::actions::STATUS;
use super::homes::UnitTypes;
use super::writer::FunctionWriter;

/// A byte of the buffer `buffer`. The runtime knows how many there are, so the program stops at
/// the access when it has no such byte.
/// REQ-CG-0003
#[derive(Clone, Copy)]
pub(super) struct BufferByte {
    pub(super) buffer: BackendValueId,
    /// A [`STATUS`].
    pub(super) number: BackendValueId,
    /// Where the program names the byte.
    pub(super) written: SourceSpan,
}

impl UnitTypes<'_> {
    /// The layout of the view of a buffer.
    /// REQ-CG-0021
    pub(super) fn header(&self, span: SourceSpan) -> Result<BackendLayout, BackendContractError> {
        let header = view_header_layout(self.layouts);
        header.ok_or_else(|| unsupported(span, "internal error: an address without a layout"))
    }
}

impl FunctionWriter<'_> {
    /// A new buffer with `length` bytes, which are zero.
    pub(super) fn new_buffer(
        &mut self,
        length: BackendValueId,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let count = BackendValueType::Integer { signed: false, width: 64 };
        let length = self.converted(length, count, span);
        let (symbol, address) = (rt::BUFFER_ALLOCATE_SYMBOL, BackendValueType::Pointer);
        self.runtime_call(symbol, vec![length], address, span)
    }

    /// Gives the buffer that is lent as `lent` the bytes of the buffer `new`, which ends. The bytes
    /// that it had before are released.
    /// REQ-CLEAN-0089
    pub(super) fn replace_buffer(
        &mut self,
        lent: BackendValueId,
        new: BackendValueId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        self.runtime_action(rt::BUFFER_MOVE_SYMBOL, vec![lent, new], span)?;
        self.runtime_action(rt::BUFFER_DROP_SYMBOL, vec![new], span)
    }

    /// The byte at `byte`, as a value of the type `held`.
    /// REQ-CG-0003
    pub(super) fn read_byte(
        &mut self,
        byte: BufferByte,
        held: HeldType,
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let given = vec![byte.buffer, byte.number];
        let read = self.runtime_call(rt::BUFFER_BYTE_AT_SYMBOL, given, STATUS, span)?;
        self.require_inside(read, byte.written);
        let ty = self.types.word(held.ty, span)?;
        Ok(self.converted(read, ty, span))
    }

    pub(super) fn write_byte(
        &mut self,
        byte: BufferByte,
        value: BackendValueId,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let given = vec![byte.buffer, byte.number, value];
        let written = self.runtime_call(rt::BUFFER_BYTE_SET_SYMBOL, given, STATUS, span)?;
        self.require_inside(written, byte.written);
        Ok(())
    }

    /// The view that `raw_slice` makes of a buffer, a start and a length: the address of its
    /// header, which lies in the frame.
    /// REQ-VIEW-0095, REQ-VIEW-0096, REQ-CG-0021, REQ-CLEAN-0063
    pub(super) fn window(
        &mut self,
        given: &[BackendValueId],
        span: SourceSpan,
    ) -> Result<BackendValueId, BackendContractError> {
        let [buffer, start, length] = *given else {
            return Err(unsupported(span, "raw_slice requires a buffer, a start and a length"));
        };
        let [start, length] = [start, length].map(|number| self.converted(number, STATUS, span));
        let header = self.types.header(span)?;
        let header = self.frame_slot(header, span);
        let view = self.pointer(header, span);
        let given = vec![view, buffer, start, length];
        let made = self.runtime_call(rt::BUFFER_VIEW_SYMBOL, given, STATUS, span)?;
        self.require_inside(made, span);
        Ok(view)
    }

    /// The program stops when `status` says that the buffer does not reach as far.
    fn require_inside(&mut self, status: BackendValueId, span: SourceSpan) {
        let reason = "Buffer index is outside the Buffer length".to_owned();
        self.instructions.push(BackendInstruction::TrapIfBufferIndexOutOfBounds {
            status,
            reason,
            span,
        });
    }
}
