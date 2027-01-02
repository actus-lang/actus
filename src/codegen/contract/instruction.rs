use crate::lexer::SourceSpan;

use super::super::backend::{
    BackendIntegerBinaryOp, BackendIntegerCompareOp, BackendIntegerUnaryOp,
};
use super::super::symbols::SymbolIdentity;
use super::BackendValueType;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BackendInstruction {
    /// A number of the type `ty`: `value` is its two's complement at 64 bits, which is extended
    /// with the sign of the type when that is wider.
    Constant {
        result: super::BackendValueId,
        ty: BackendValueType,
        value: u64,
        span: SourceSpan,
    },
    FloatConstant {
        result: super::BackendValueId,
        ty: BackendValueType,
        bits: u64,
        span: SourceSpan,
    },
    StringLiteral {
        result: super::BackendValueId,
        value: String,
        span: SourceSpan,
    },
    IntegerBinary {
        result: super::BackendValueId,
        operation: BackendIntegerBinaryOp,
        left: super::BackendValueId,
        right: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    IntegerCast {
        result: super::BackendValueId,
        source: super::BackendValueId,
        source_type: BackendValueType,
        target_type: BackendValueType,
        span: SourceSpan,
    },
    TrapIfZero {
        value: super::BackendValueId,
        reason: String,
        span: SourceSpan,
    },
    TrapIfSignedDivisionOverflow {
        left: super::BackendValueId,
        right: super::BackendValueId,
        width: u8,
        reason: String,
        span: SourceSpan,
    },
    TrapIfShiftCountOutOfRange {
        count: super::BackendValueId,
        width: u8,
        reason: String,
        span: SourceSpan,
    },
    TrapIfArrayIndexOutOfBounds {
        index: super::BackendValueId,
        /// Whether the type of the index holds negative numbers, which are out of bounds.
        signed: bool,
        capacity: u32,
        reason: String,
        span: SourceSpan,
    },
    /// Fails when a runtime status value, such as the result of a Buffer byte
    /// access, is negative.
    TrapIfBufferIndexOutOfBounds {
        status: super::BackendValueId,
        reason: String,
        span: SourceSpan,
    },
    IntegerCompare {
        result: super::BackendValueId,
        operation: BackendIntegerCompareOp,
        left: super::BackendValueId,
        right: super::BackendValueId,
        signed: bool,
        span: SourceSpan,
    },
    /// IEEE 754 negation of a float value. It flips the sign bit and never traps.
    FloatNegate {
        result: super::BackendValueId,
        operand: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    FloatCompare {
        result: super::BackendValueId,
        operation: BackendIntegerCompareOp,
        left: super::BackendValueId,
        right: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    /// The value of an `Option` whose payload is an address (`NichePointerOption`): the address,
    /// or the null address for `None`.
    AddressOptionConstruct {
        result: super::BackendValueId,
        payload: Option<super::BackendValueId>,
        span: SourceSpan,
    },
    /// The tag of such an `Option`, a number of 32 bits.
    AddressOptionTag {
        result: super::BackendValueId,
        subject: super::BackendValueId,
        span: SourceSpan,
    },
    /// The address that such an `Option` is when it is `Some`.
    AddressOptionPayload {
        result: super::BackendValueId,
        subject: super::BackendValueId,
        span: SourceSpan,
    },
    IntegerUnary {
        result: super::BackendValueId,
        operation: BackendIntegerUnaryOp,
        operand: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    /// A callee that fills a return slot takes the address of it before its participants, and the
    /// call makes no value.
    /// REQ-CG-0122
    Call {
        callee: SymbolIdentity,
        arguments: Vec<super::BackendValueId>,
        result: Option<super::BackendValueId>,
        span: SourceSpan,
    },
    /// REQ-CG-0012: builds the two-word record of an `abs dynamic` role
    /// object: the address `data` of the concrete object and the address of
    /// the vtable `vtable`, whose slots hold the functions `slots` in the
    /// canonical slot order. The result is the address of the record, which
    /// lives until the function returns; the object only borrows `data`.
    DynamicObjectConstruct {
        result: super::BackendValueId,
        data: super::BackendValueId,
        vtable: SymbolIdentity,
        slots: Vec<SymbolIdentity>,
        span: SourceSpan,
    },
    /// REQ-CG-0012: calls the function in slot `slot` of the vtable of the
    /// dynamic object at `receiver` with the object's data address first and
    /// `arguments` after it. `callee` is a performer of the role whose
    /// signature (with the receiver passed by address) is the signature of
    /// the indirect call; it is never the function that runs. Without `result`, the first of
    /// `arguments` is the place for a result that the callee writes there (REQ-CG-0122).
    DynamicCall {
        callee: SymbolIdentity,
        receiver: super::BackendValueId,
        slot: u32,
        arguments: Vec<super::BackendValueId>,
        result: Option<super::BackendValueId>,
        span: SourceSpan,
    },
    Branch {
        condition: super::BackendValueId,
        then_block: super::BackendBlockId,
        else_block: super::BackendBlockId,
        then_arguments: Vec<super::BackendEdgeArgument>,
        else_arguments: Vec<super::BackendEdgeArgument>,
        span: SourceSpan,
    },
    Jump {
        target: super::BackendBlockId,
        arguments: Vec<super::BackendEdgeArgument>,
        span: SourceSpan,
    },
    Return {
        value: Option<super::BackendValueId>,
        span: SourceSpan,
    },
    Trap {
        reason: String,
        span: SourceSpan,
    },
    /// The address of a place of `layout` in the frame of the function, which is there until the
    /// function returns. Nothing is written to it. It stands in the first block.
    /// REQ-CG-0121
    FrameSlot {
        result: super::BackendValueId,
        layout: super::BackendLayout,
        span: SourceSpan,
    },
    /// The address of the place where the caller takes the result. A function that writes its
    /// result there returns without a value.
    /// REQ-CG-0122
    ReturnSlotAddress {
        result: super::BackendValueId,
        span: SourceSpan,
    },
    /// Writes zero to `size` bytes at `address`.
    /// REQ-CG-0123
    StorageZero {
        address: super::BackendValueId,
        size: u32,
        alignment: u32,
        span: SourceSpan,
    },
    MemoryCopy {
        destination: super::BackendValueId,
        source: super::BackendValueId,
        size: u32,
        alignment: u32,
        span: SourceSpan,
    },
    ScalarLoanLoad {
        result: super::BackendValueId,
        address: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    ScalarLoanStore {
        address: super::BackendValueId,
        value: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    ScalarLoanMaterialize {
        result: super::BackendValueId,
        value: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    AggregateFieldLoad {
        result: super::BackendValueId,
        base: super::BackendValueId,
        aggregate_layout: super::BackendLayout,
        offset: u32,
        field_layout: super::BackendLayout,
        ty: BackendValueType,
        span: SourceSpan,
    },
    AggregateFieldStore {
        base: super::BackendValueId,
        aggregate_layout: super::BackendLayout,
        offset: u32,
        field_layout: super::BackendLayout,
        value: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    PackedFieldLoad {
        result: super::BackendValueId,
        base: super::BackendValueId,
        aggregate_layout: super::BackendLayout,
        storage_layout: super::BackendLayout,
        bit_offset: u16,
        width: u8,
        big_endian: bool,
        ty: BackendValueType,
        span: SourceSpan,
    },
    PackedFieldStore {
        base: super::BackendValueId,
        aggregate_layout: super::BackendLayout,
        storage_layout: super::BackendLayout,
        bit_offset: u16,
        width: u8,
        big_endian: bool,
        value: super::BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
    },
    ArrayElementLoad {
        result: super::BackendValueId,
        base: super::BackendValueId,
        index: super::BackendValueId,
        aggregate_layout: super::BackendLayout,
        element_layout: super::BackendLayout,
        element_type: BackendValueType,
        capacity: u32,
        big_endian: bool,
        span: SourceSpan,
    },
    ArrayElementStore {
        base: super::BackendValueId,
        index: super::BackendValueId,
        aggregate_layout: super::BackendLayout,
        element_layout: super::BackendLayout,
        element_type: BackendValueType,
        value: super::BackendValueId,
        capacity: u32,
        big_endian: bool,
        span: SourceSpan,
    },
}

impl BackendInstruction {
    /// The symbols of the functions this instruction calls or stores in a
    /// vtable, which must stay in the module while the instruction does.
    pub fn referenced_functions(&self) -> Vec<&SymbolIdentity> {
        match self {
            Self::Call { callee, .. } | Self::DynamicCall { callee, .. } => vec![callee],
            Self::DynamicObjectConstruct { slots, .. } => slots.iter().collect(),
            _ => Vec::new(),
        }
    }
}
