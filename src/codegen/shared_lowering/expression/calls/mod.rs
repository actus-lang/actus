mod arguments;
mod boxed;
mod constructors;
mod dynamic;
mod loan;
mod lowering;
mod print;
mod resolution;
mod runtime;

pub(super) use arguments::parameter_takes_value;
pub(super) use dynamic::word_address;
pub(super) use lowering::{lower_call, lower_unit_call, makes_value};
pub(super) use resolution::names_action;
