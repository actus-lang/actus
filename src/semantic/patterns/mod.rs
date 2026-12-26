mod arm_values;
mod bindings;
mod coverage;
mod diagnostics;
mod guards;
mod moves;
mod subjects;
mod validation;

pub(in crate::semantic) use coverage::case_body_tail;
pub(crate) use guards::GuardWatch;

use crate::semantic::{analyzer, errors, state};

#[cfg(test)]
mod tests;
