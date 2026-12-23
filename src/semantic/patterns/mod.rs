mod arm_values;
mod bindings;
mod coverage;
mod diagnostics;
mod guard_watch;
mod moves;
mod validation;

pub(crate) use guard_watch::GuardWatch;

use crate::semantic::{analyzer, errors, state};

#[cfg(test)]
mod tests;
