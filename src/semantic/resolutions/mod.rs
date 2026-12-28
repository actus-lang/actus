//! What every call and every variant of a program names (ADR-0148, step M1).

mod callable;
#[cfg(test)]
mod tests;

pub(in crate::semantic) use callable::performer_of;
pub use callable::{CallableId, MethodId};
