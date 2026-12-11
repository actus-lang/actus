use crate::ast::Argument;
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendPassingMode,
    BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::super::SharedExpressionProvider;
use super::super::super::errors::expression_span;
use super::loan::{self, ScalarLoanWriteback};

pub(super) struct LoweredArguments {
    pub(super) values: Vec<BackendValueId>,
    pub(super) writebacks: Vec<ScalarLoanWriteback>,
}

/// How the arguments of a call are passed: the mode, the name and the type of
/// each parameter, and the role of each parameter that takes a dynamic object
/// (REQ-CG-0012).
pub(super) struct ArgumentShape<'a> {
    callee: &'a str,
    modes: Vec<BackendPassingMode>,
    names: Vec<String>,
    types: Vec<BackendValueType>,
    roles: Vec<Option<String>>,
}

impl<'a> ArgumentShape<'a> {
    /// The shape of the parameters of `callee` after its first `skipped` ones.
    pub(super) fn of_callee(
        provider: &SharedExpressionProvider<'_>,
        callee: &'a str,
        skipped: usize,
    ) -> Self {
        let modes = provider.parameter_modes.get(callee).cloned().unwrap_or_default();
        let parameters = provider.callee_parameters.get(callee).map_or(&[][..], Vec::as_slice);
        let (names, types) = parameters.iter().skip(skipped).cloned().unzip();
        let roles = provider.dispatch.parameter_roles(callee).to_vec();
        Self {
            callee,
            modes: modes.into_iter().skip(skipped).collect(),
            names,
            types,
            roles: roles.into_iter().skip(skipped).collect(),
        }
    }
}

impl ArgumentShape<'_> {
    /// The place, among the parameters, of the one that `argument`, the
    /// argument written at `written`, names; an argument without a label is
    /// given to the parameter at its own place.
    /// REQ-CG-0037
    fn position(&self, written: usize, argument: &Argument) -> usize {
        let Some(label) = &argument.name else { return written };
        let intrinsic = crate::ast::lookup_call_intrinsic(self.callee).map(|kind| kind.spec());
        self.names
            .iter()
            .position(|name| name == label)
            .or_else(|| intrinsic?.parameters.iter().position(|name| name == label))
            .unwrap_or(written)
    }
}

/// Whether the parameter of `callee` that `argument` is given to takes a
/// scalar, or an enum whose variants carry nothing, which is passed as one.
pub(in crate::codegen::shared_lowering::expression) fn parameter_is_scalar(
    provider: &SharedExpressionProvider<'_>,
    callee: &str,
    written: usize,
    argument: &Argument,
) -> bool {
    let shape = ArgumentShape::of_callee(provider, callee, 0);
    matches!(
        shape.types.get(shape.position(written, argument)),
        Some(
            BackendValueType::Bool
                | BackendValueType::Integer { .. }
                | BackendValueType::Float { .. }
        )
    )
}

/// REQ-CG-0037: the arguments are evaluated in the order they are written and
/// handed over in the order their parameters are declared.
pub(super) fn lower_arguments(
    provider: &mut SharedExpressionProvider<'_>,
    callee: &str,
    arguments: &[Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<LoweredArguments, BackendContractError> {
    let shape = ArgumentShape::of_callee(provider, callee, 0);
    lower_arguments_for(provider, &shape, arguments, span, instructions)
}

pub(super) fn lower_arguments_for(
    provider: &mut SharedExpressionProvider<'_>,
    shape: &ArgumentShape<'_>,
    arguments: &[Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<LoweredArguments, BackendContractError> {
    let mut values = Vec::with_capacity(arguments.len());
    let mut writebacks = Vec::new();
    for (written, argument) in arguments.iter().enumerate() {
        let index = shape.position(written, argument);
        let (value, writeback) = lower_argument(
            provider,
            argument,
            shape.callee,
            shape.modes.get(index),
            span,
            instructions,
        )?;
        let value = match shape.roles.get(index).and_then(Option::as_deref) {
            Some(role) => {
                super::dynamic::to_dynamic_object(provider, value, role, span, instructions)?
            }
            None => value,
        };
        let expected = shape.types.get(index).copied();
        let value = coerce_call_argument(provider, value, expected, span, instructions);
        values.push((index, value));
        if let Some(writeback) = writeback {
            writebacks.push(writeback);
        }
    }
    values.sort_by_key(|(index, _)| *index);
    let values = values.into_iter().map(|(_, value)| value).collect();
    Ok(LoweredArguments { values, writebacks })
}

/// Lowers one argument as its parameter's passing mode takes it. A large
/// aggregate that the callee takes over (`erg` or `dat`) goes over in a heap block of its own, which
/// the callee owns as the owner of its parameter and releases at its exits:
/// the block of an owner, a literal or a `dat` parameter is handed over as it
/// is, and a value that has none (a call result in the return slot) is copied
/// into a new block.
/// REQ-CG-0027, REQ-CLEAN-0084
fn lower_argument(
    provider: &mut SharedExpressionProvider<'_>,
    argument: &Argument,
    callee: &str,
    mode: Option<&BackendPassingMode>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, Option<ScalarLoanWriteback>), BackendContractError> {
    let place = expression_span(&argument.expression);
    if provider.exits.is_some_and(|exits| exits.lends_contents(place)) {
        return lower_lent_contents(provider, argument, mode, span, instructions);
    }
    if let Some(BackendPassingMode::ExclusiveLoan { layout }) = mode {
        let value = loan::lower_aggregate_loan_argument(
            provider,
            &argument.expression,
            callee,
            *layout,
            span,
            instructions,
        )?;
        return Ok((value, None));
    }
    if let Some(BackendPassingMode::OwnershipTransfer { .. }) = mode {
        let value = provider.lower_expression(&argument.expression, instructions)?;
        let value = super::super::heap_blocks::own_large_value(provider, value, span, instructions);
        return Ok((value, None));
    }
    let Some(BackendPassingMode::ExclusiveScalarLoan { ty }) = mode else {
        return Ok((provider.lower_expression(&argument.expression, instructions)?, None));
    };
    loan::lower_scalar_loan_argument(provider, argument, *ty, span, instructions)
}

/// REQ-STD-0020: the contents of the box `argument` as their parameter takes them. A parameter
/// that borrows a value of one word takes its address, which the box is; any other takes the
/// value or the place that the block holds.
fn lower_lent_contents(
    provider: &mut SharedExpressionProvider<'_>,
    argument: &Argument,
    mode: Option<&BackendPassingMode>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, Option<ScalarLoanWriteback>), BackendContractError> {
    let owner = provider.lower_expression(&argument.expression, instructions)?;
    if let Some(BackendPassingMode::ExclusiveScalarLoan { .. }) = mode {
        return Ok((owner, None));
    }
    let place = super::super::boxed::contents_place(provider, owner, span, instructions)?;
    Ok((place, None))
}

/// The integer argument `value` at the type `expected` of its parameter: an unsuffixed literal
/// that fits is written at that type, any other integer is cast to it.
/// REQ-TYPE-0029, BUG-0222: a literal argument is not cut to the default width.
fn coerce_call_argument(
    provider: &mut SharedExpressionProvider<'_>,
    value: BackendValueId,
    expected: Option<BackendValueType>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> BackendValueId {
    let Some(target_type @ BackendValueType::Integer { .. }) = expected else { return value };
    let Some(source_type @ BackendValueType::Integer { .. }) = provider.value_type(value) else {
        return value;
    };
    if source_type == target_type {
        return value;
    }
    let value =
        super::super::state::retype_integer_literal(provider, value, target_type, instructions);
    if provider.value_type(value) == expected {
        return value;
    }
    let converted = provider.allocate();
    provider.remember_value(converted, target_type);
    instructions.push(BackendInstruction::IntegerCast {
        result: converted,
        source: value,
        source_type,
        target_type,
        span,
    });
    converted
}
