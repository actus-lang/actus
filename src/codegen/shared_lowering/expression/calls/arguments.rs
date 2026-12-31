use crate::ast::{Argument, NodeId};
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendPassingMode,
    BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::semantic::{Callee, ResolvedCall};

use super::super::super::SharedExpressionProvider;
use super::super::super::errors::expression_span;
use super::super::super::lowered_callees::{LoweredCallee, LoweredParameter};
use super::super::aggregate::{Place, lower_place};
use super::loan::{self, LoanWriteback};

pub(super) struct LoweredArguments {
    pub(super) values: Vec<BackendValueId>,
    pub(super) writebacks: Vec<LoanWriteback>,
}

/// How the arguments of a call are passed: the parameters of the callee, and which of them each
/// argument stands for.
/// REQ-CG-0090
pub(super) struct ArgumentShape<'a> {
    /// `None` for an action of the language, whose operands are plain values.
    callee: Option<&'a LoweredCallee>,
    /// The place of the parameter of each argument, in the order in which they are written.
    places: &'a [usize],
}

impl<'a> ArgumentShape<'a> {
    pub(super) fn of_callee(callee: &'a LoweredCallee, places: &'a [usize]) -> Self {
        Self { callee: Some(callee), places }
    }

    /// The shape of the operands of an action of the language.
    pub(super) fn of_action(places: &'a [usize]) -> Self {
        Self { callee: None, places }
    }

    fn parameter(&self, place: usize) -> Option<&'a LoweredParameter> {
        self.callee?.parameters.get(place)
    }

    /// Whether what the callee gives back can hold a view, so that a view of an argument can
    /// outlive the call.
    fn keeps_view(&self, provider: &SharedExpressionProvider<'_>) -> bool {
        let given = self.callee.and_then(|callee| callee.gives.type_name.as_ref());
        given.is_some_and(|given| provider.layouts.holds_view(given))
    }
}

/// Whether the parameter that the argument written at `argument` of the call `call` stands for
/// takes a scalar, or an enum whose variants carry nothing, which is passed as one.
pub(in crate::codegen::shared_lowering::expression) fn parameter_is_scalar(
    provider: &SharedExpressionProvider<'_>,
    call: NodeId,
    argument: usize,
) -> bool {
    let call = provider.resolutions.and_then(|resolutions| resolutions.call(call));
    let Some(ResolvedCall { callee: Callee::Callable(callable), parameters }) = call else {
        return false;
    };
    let callee = provider.callees.of(callable);
    let parameter = callee.and_then(|callee| callee.parameters.get(*parameters.get(argument)?));
    matches!(
        parameter.map(|parameter| parameter.ty),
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
    shape: &ArgumentShape<'_>,
    arguments: &[Argument],
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<LoweredArguments, BackendContractError> {
    let mut values = Vec::with_capacity(arguments.len());
    let mut writebacks = Vec::new();
    for (written, argument) in arguments.iter().enumerate() {
        let index = shape.places[written];
        let (value, writeback) =
            lower_argument(provider, (argument, index), shape, span, instructions)?;
        let parameter = shape.parameter(index);
        let value = match parameter.and_then(|parameter| parameter.dynamic_role.as_deref()) {
            Some(role) => {
                super::dynamic::to_dynamic_object(provider, value, role, span, instructions)?
            }
            None => value,
        };
        let expected = parameter.map(|parameter| parameter.ty);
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
    (argument, index): (&Argument, usize),
    shape: &ArgumentShape<'_>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, Option<LoanWriteback>), BackendContractError> {
    let parameter = shape.parameter(index);
    let mode = parameter.map(|parameter| &parameter.mode);
    let lent_word = parameter.and_then(|parameter| parameter.mode.lent_word(parameter.ty));
    let place = expression_span(&argument.expression);
    if provider.exits.is_some_and(|exits| exits.lends_contents(place)) {
        return lower_lent_contents(provider, argument, lent_word.is_some(), span, instructions);
    }
    if let Some(ty) = lent_word {
        return loan::lower_scalar_loan_argument(provider, argument, ty, span, instructions);
    }
    let value = match lower_place(provider, &argument.expression, instructions)? {
        Place::PackedArray(array) => {
            let lent = (argument.role.clone(), shape.keeps_view(provider));
            return loan::lower_packed_array_argument(provider, array, lent, instructions);
        }
        Place::Value(value) => value,
    };
    let value = match mode {
        Some(BackendPassingMode::ExclusiveLoan { layout }) => {
            let callee = shape.callee.map_or("", |callee| &callee.name);
            loan::lower_aggregate_loan(provider, value, (callee, *layout), span, instructions)?
        }
        Some(BackendPassingMode::OwnershipTransfer { .. }) => {
            super::super::heap_blocks::own_large_value(provider, value, span, instructions)
        }
        _ => value,
    };
    Ok((value, None))
}

/// REQ-STD-0020: the contents of the box `argument` as their parameter takes them. A parameter
/// that borrows a value of one word takes its address, which the box is; any other takes the
/// value or the place that the block holds.
fn lower_lent_contents(
    provider: &mut SharedExpressionProvider<'_>,
    argument: &Argument,
    lends_word: bool,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, Option<LoanWriteback>), BackendContractError> {
    let owner = provider.lower_expression(&argument.expression, instructions)?;
    if lends_word {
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
