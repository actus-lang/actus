mod analysis;
pub(in crate::semantic) mod arm_joins;
mod bounded;
mod constants;
mod declarations;
mod expressions;
mod judged_nodes;
mod lifecycle;
mod loops;
mod operator_validation;
mod state;
mod statements;
mod validation;
mod verb;

use crate::semantic::{cleanup, errors, model};
pub use analysis::{Analysis, analyze, analyze_program};
pub(crate) use analysis::{analyze_accepted, analyze_decided, analyze_resolved};
pub(crate) use analysis::{
    validate_bounded_recursion, validate_stack_limit_dynamic_dispatch,
    validate_stack_limit_native_claims, validate_stack_limit_recursion,
};
pub(in crate::semantic) use arm_joins::BlockValue;
pub(in crate::semantic) use expressions::rules::is_unsigned_integer_type_name;
pub(crate) use expressions::rules::{
    cast_literal_fits, is_integer_type_name, parse_integer_magnitude,
};
pub(in crate::semantic) use judged_nodes::{JudgedNode, JudgedNodes};
pub(in crate::semantic) use loops::{Ended, WaitingCheck};
pub(in crate::semantic) use operator_validation::constant_sign_error;
pub(crate) use state::{Analyzer, ScopeFrame};
pub(crate) use validation::{
    canonical_type_name, expression_span, try_type_mismatch, type_contains_float,
    type_name_text_contains_float,
};
