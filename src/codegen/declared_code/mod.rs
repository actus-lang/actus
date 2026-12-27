//! The code that the declarations of a program stand for, written out before the analysis and the
//! lowering.

mod frame_validators;
mod normalization;

pub(crate) use normalization::normalize_program;

#[cfg(test)]
mod tests;
