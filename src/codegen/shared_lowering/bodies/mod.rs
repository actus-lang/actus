//! The functions of a unit, made from its bodies in MIRA (ADR-0148, step M3).
//!
//! A body already holds every action in the order in which it happens, so nothing is decided here:
//! each action becomes the instructions that perform it, and each participant gets a home.
//! REQ-CG-0117

mod blocks;
mod calls;
mod console;
mod constants;
mod functions;
mod homes;
mod liveness;
mod operators;
#[cfg(test)]
mod tests;

pub(super) use console::{ConsoleCall, ConsoleValue};
pub(super) use constants::integer_constant;
pub(super) use functions::{BodyUnit, is_lowered_from_mira, lower_bodies};
pub(super) use operators::push_operation_traps;
