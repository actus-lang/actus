//! What a rule asks about a node that the analysis has finished (ADR-0148, step M1).
//!
//! REQ-CG-0050: the record of the node answers, and no rule works its type out again.

use crate::ast::{Expr, HeldType};
use crate::semantic::analyzer::Analyzer;

use super::literals::owned_default;

impl Analyzer {
    /// The type of the value that `expression` hands over, or the type that its form names where
    /// control leaves it (REQ-CG-0051). An unsuffixed literal that no action gave a type is an
    /// `Int` or an `f64` (REQ-CG-0055, REQ-CG-0058). `None` when nothing is handed over.
    /// REQ-CG-0079
    ///
    /// # Panics
    ///
    /// When `expression` is no such literal and has no record: the rule asks before the analysis
    /// has finished the node, which is a fault of the compiler and never of the program.
    pub(in crate::semantic) fn type_of(&self, expression: &Expr) -> Option<HeldType> {
        match self.recorded(expression.id()) {
            Some(handed) => handed.named_type(),
            None if expression.is_plain_numeric_literal() => owned_default(expression).named_type(),
            None => {
                panic!("REQ-CG-0079: a rule asks for the type of {expression:?} before its record")
            }
        }
    }
}
