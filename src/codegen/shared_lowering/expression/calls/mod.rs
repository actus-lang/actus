mod arguments;
mod boxed;
mod constructors;
mod dynamic;
mod loan;
mod lowering;
mod print;
mod resolution;
mod runtime;

pub(super) use arguments::parameter_is_scalar;
pub(super) use dynamic::word_address;
pub(super) use lowering::{callee_for, lower_call, lower_unit_call, makes_value};
