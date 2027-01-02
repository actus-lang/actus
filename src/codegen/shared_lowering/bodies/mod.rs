//! The functions of a unit, made from its bodies in MIRA (ADR-0148, step M3).
//!
//! A body already holds every action in the order in which it happens, so nothing is decided here:
//! each action becomes the instructions that perform it, and each participant gets a home.
//! REQ-CG-0117

mod actions;
mod arenas;
mod arguments;
mod bits;
mod blocks;
mod boxes;
mod buffers;
mod building;
mod calls;
mod console;
mod constants;
mod elements;
mod ends;
mod functions;
mod homes;
mod liveness;
mod memory;
mod objects;
mod operators;
mod places;
mod storage;
#[cfg(test)]
mod tests;
mod transfers;
mod writer;

pub(super) use functions::{BodyUnit, lower_bodies};
