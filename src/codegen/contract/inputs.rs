use super::{BackendInstruction, BackendValueId};

impl BackendInstruction {
    /// The values this instruction reads, in operand order. A back end orders
    /// the blocks of a function by them, so a block follows the blocks that
    /// define the values it reads.
    pub fn input_values(&self) -> Vec<BackendValueId> {
        match self {
            Self::IntegerBinary { left, right, .. }
            | Self::IntegerCompare { left, right, .. }
            | Self::FloatCompare { left, right, .. }
            | Self::TrapIfSignedDivisionOverflow { left, right, .. } => vec![*left, *right],
            Self::IntegerCast { source, .. }
            | Self::IntegerUnary { operand: source, .. }
            | Self::FloatNegate { operand: source, .. }
            | Self::TrapIfZero { value: source, .. }
            | Self::TrapIfShiftCountOutOfRange { count: source, .. }
            | Self::TrapIfArrayIndexOutOfBounds { index: source, .. }
            | Self::TrapIfBufferIndexOutOfBounds { status: source, .. }
            | Self::AddressOptionTag { subject: source, .. }
            | Self::AddressOptionPayload { subject: source, .. } => vec![*source],
            Self::AddressOptionConstruct { payload, .. } => payload.iter().copied().collect(),
            Self::Call { arguments, .. } => arguments.clone(),
            Self::DynamicObjectConstruct { data, .. } => vec![*data],
            Self::Jump { arguments, .. } => arguments.iter().map(|edge| edge.value).collect(),
            Self::Return { value, .. } => value.iter().copied().collect(),
            Self::MemoryCopy { destination, source, .. } => vec![*destination, *source],
            Self::ScalarLoanLoad { address, .. } | Self::StorageZero { address, .. } => {
                vec![*address]
            }
            Self::ScalarLoanStore { address, value, .. } => vec![*address, *value],
            Self::ScalarLoanMaterialize { value, .. } => vec![*value],
            Self::Constant { .. }
            | Self::FloatConstant { .. }
            | Self::StringLiteral { .. }
            | Self::FrameSlot { .. }
            | Self::ReturnSlotAddress { .. }
            | Self::Trap { .. } => Vec::new(),
            Self::Branch { .. }
            | Self::DynamicCall { .. }
            | Self::AggregateFieldLoad { .. }
            | Self::AggregateFieldStore { .. }
            | Self::PackedFieldLoad { .. }
            | Self::PackedFieldStore { .. }
            | Self::ArrayElementLoad { .. }
            | Self::ArrayElementStore { .. } => self.compound_inputs(),
        }
    }

    /// The value that the instruction makes, if it makes one.
    pub(in crate::codegen) fn result(&self) -> Option<BackendValueId> {
        match self {
            Self::Constant { result, .. }
            | Self::FloatConstant { result, .. }
            | Self::StringLiteral { result, .. }
            | Self::IntegerBinary { result, .. }
            | Self::IntegerCast { result, .. }
            | Self::IntegerCompare { result, .. }
            | Self::FloatCompare { result, .. }
            | Self::FloatNegate { result, .. }
            | Self::AddressOptionTag { result, .. }
            | Self::AddressOptionPayload { result, .. }
            | Self::AddressOptionConstruct { result, .. }
            | Self::IntegerUnary { result, .. }
            | Self::ScalarLoanLoad { result, .. }
            | Self::ScalarLoanMaterialize { result, .. }
            | Self::FrameSlot { result, .. }
            | Self::ReturnSlotAddress { result, .. }
            | Self::DynamicObjectConstruct { result, .. }
            | Self::AggregateFieldLoad { result, .. }
            | Self::PackedFieldLoad { result, .. }
            | Self::ArrayElementLoad { result, .. } => Some(*result),
            Self::Call { result, .. } | Self::DynamicCall { result, .. } => *result,
            _ => None,
        }
    }

    /// The values that a call through a vtable, or an instruction on an
    /// aggregate or a part of one, reads.
    fn compound_inputs(&self) -> Vec<BackendValueId> {
        match self {
            Self::Branch { condition, then_arguments, else_arguments, .. } => {
                let edges = then_arguments.iter().chain(else_arguments);
                std::iter::once(*condition).chain(edges.map(|edge| edge.value)).collect()
            }
            Self::DynamicCall { receiver, arguments, .. } => {
                std::iter::once(*receiver).chain(arguments.iter().copied()).collect()
            }
            Self::AggregateFieldLoad { base, .. } | Self::PackedFieldLoad { base, .. } => {
                vec![*base]
            }
            Self::ArrayElementLoad { base, index, .. } => vec![*base, *index],
            Self::AggregateFieldStore { base, value, .. }
            | Self::PackedFieldStore { base, value, .. } => vec![*base, *value],
            Self::ArrayElementStore { base, index, value, .. } => vec![*base, *index, *value],
            _ => Vec::new(),
        }
    }
}
