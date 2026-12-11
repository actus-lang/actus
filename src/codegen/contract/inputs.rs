use super::{BackendAggregateField, BackendInstruction, BackendValueId};

fn field_values(fields: &[BackendAggregateField]) -> impl Iterator<Item = BackendValueId> + '_ {
    fields.iter().map(|field| field.value)
}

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
            Self::ScalarSelect { condition, then_value, else_value, .. } => {
                vec![*condition, *then_value, *else_value]
            }
            Self::IntegerCast { source, .. }
            | Self::FloatCast { source, .. }
            | Self::IntegerUnary { operand: source, .. }
            | Self::FloatNegate { operand: source, .. }
            | Self::TrapIfZero { value: source, .. }
            | Self::TrapIfShiftCountOutOfRange { count: source, .. }
            | Self::TrapIfArrayIndexOutOfBounds { index: source, .. }
            | Self::TrapIfBufferIndexOutOfBounds { status: source, .. }
            | Self::EnumDiscriminant { subject: source, .. }
            | Self::EnumPayload { subject: source, .. }
            | Self::EnumPayloadBinding { subject: source, .. } => vec![*source],
            Self::EnumConstruct { payload, .. } => payload.iter().copied().collect(),
            Self::Call { arguments, .. } => arguments.clone(),
            Self::DynamicObjectConstruct { data, .. } => vec![*data],
            Self::Branch { condition, then_arguments, else_arguments, .. } => {
                let edges = then_arguments.iter().chain(else_arguments);
                std::iter::once(*condition).chain(edges.map(|edge| edge.value)).collect()
            }
            Self::Jump { arguments, .. } => arguments.iter().map(|edge| edge.value).collect(),
            Self::Return { value, .. } => value.iter().copied().collect(),
            Self::MemoryCopy { destination, source, .. } => vec![*destination, *source],
            Self::ScalarLoanLoad { address, .. } => vec![*address],
            Self::ScalarLoanStore { address, value, .. } => vec![*address, *value],
            Self::ScalarLoanMaterialize { value, .. } => vec![*value],
            Self::ArenaPlace { arena, value, .. } => vec![*arena, *value],
            Self::Cleanup { operand, .. } => operand.iter().map(|c| c.value).collect(),
            Self::CleanupWhen { condition, operand: o, .. } => vec![*condition, o.value],
            Self::Constant { .. }
            | Self::FloatConstant { .. }
            | Self::StringLiteral { .. }
            | Self::ArenaConstruct { .. }
            | Self::Fail { .. }
            | Self::Trap { .. } => Vec::new(),
            Self::DynamicCall { .. }
            | Self::ReleaseElements { .. }
            | Self::AggregateConstruct { .. }
            | Self::AggregateCopy { .. }
            | Self::AggregateFieldLoad { .. }
            | Self::AggregateFieldLoadWhen { .. }
            | Self::AggregateInitializeWhen { .. }
            | Self::AggregateFieldStore { .. }
            | Self::PackedFieldLoad { .. }
            | Self::PackedFieldStore { .. }
            | Self::ArrayElementLoad { .. }
            | Self::ArrayElementStore { .. } => self.compound_inputs(),
        }
    }

    /// The values that a call through a vtable, or an instruction on an
    /// aggregate or a part of one, reads.
    fn compound_inputs(&self) -> Vec<BackendValueId> {
        match self {
            Self::DynamicCall { receiver, arguments, .. } => {
                std::iter::once(*receiver).chain(arguments.iter().copied()).collect()
            }
            Self::ReleaseElements { condition, base, .. } => {
                condition.iter().copied().chain([*base]).collect()
            }
            Self::AggregateConstruct { fields, .. } => field_values(fields).collect(),
            Self::AggregateCopy { source, .. } => vec![*source],
            Self::AggregateFieldLoad { base, .. }
            | Self::PackedFieldLoad { base, .. }
            | Self::ArrayElementLoad { base, .. } => vec![*base],
            Self::AggregateFieldLoadWhen { condition, base, .. } => vec![*condition, *base],
            Self::AggregateInitializeWhen { condition, base, fields, .. } => {
                field_values(fields).chain([*condition, *base]).collect()
            }
            Self::AggregateFieldStore { base, value, .. }
            | Self::PackedFieldStore { base, value, .. } => vec![*base, *value],
            Self::ArrayElementStore { base, index, value, .. } => vec![*base, *index, *value],
            _ => Vec::new(),
        }
    }
}
