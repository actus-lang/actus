use crate::ast::Argument;
use crate::codegen::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendPassingMode,
    BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;

use super::super::super::SharedExpressionProvider;
use super::super::super::errors::expression_span;
use super::super::aggregate::{Place, lower_place};
use super::loan::{self, LoanWriteback};

pub(super) struct LoweredArguments {
    pub(super) values: Vec<BackendValueId>,
    pub(super) writebacks: Vec<LoanWriteback>,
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
    /// Whether what the callee gives back can hold a view of an argument.
    keeps_view: bool,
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
            keeps_view: gives_view(provider, callee),
        }
    }
}

/// Whether what `callee` gives back can hold a view, so that a view of an argument can outlive
/// the call.
fn gives_view(provider: &SharedExpressionProvider<'_>, callee: &str) -> bool {
    let given = provider.return_nominal_types.get(callee).and_then(Option::as_ref);
    given.is_some_and(|given| provider.layouts.holds_view(given))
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

    /// The value of one word that the parameter at `index` is lent the place of.
    fn lent_word(&self, index: usize) -> Option<BackendValueType> {
        self.modes.get(index)?.lent_word(*self.types.get(index)?)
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
        let (value, writeback) =
            lower_argument(provider, (argument, index), shape, span, instructions)?;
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
    (argument, index): (&Argument, usize),
    shape: &ArgumentShape<'_>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(BackendValueId, Option<LoanWriteback>), BackendContractError> {
    let mode = shape.modes.get(index);
    let lent_word = shape.lent_word(index);
    let place = expression_span(&argument.expression);
    if provider.exits.is_some_and(|exits| exits.lends_contents(place)) {
        return lower_lent_contents(provider, argument, lent_word.is_some(), span, instructions);
    }
    if let Some(ty) = lent_word {
        return loan::lower_scalar_loan_argument(provider, argument, ty, span, instructions);
    }
    let value = match lower_place(provider, &argument.expression, instructions)? {
        Place::PackedArray(array) => {
            let lent = (argument.role.clone(), shape.keeps_view);
            return loan::lower_packed_array_argument(provider, array, lent, instructions);
        }
        Place::Value(value) => value,
    };
    let value = match mode {
        Some(BackendPassingMode::ExclusiveLoan { layout }) => {
            let lent = (shape.callee, *layout);
            loan::lower_aggregate_loan(provider, value, lent, span, instructions)?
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
