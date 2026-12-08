//! A `Result` or an `Option` that a statement discards (REQ-TYPE-0018, REQ-TYPE-0019), and the
//! explicit discard `drop(value);` (REQ-TYPE-0020).

use crate::ast::Expr;
use crate::semantic::{UnhandledCarrier, UnhandledValue};

use super::super::canonical_type_name;
use super::super::validation::expression_span;
use super::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-TYPE-0018: every `Result` and every `Option` is implicitly must-use, so an expression
    /// that is a statement of its own and has one of them as its value is rejected with `E1120`.
    /// REQ-TYPE-0019: the tail of an arm of a `case` or an `if` whose value is used is that value,
    /// not a discard; a `case` or an `if` that is a statement is checked at the tails of its arms,
    /// so a `case` or an `if` expression is never reported as a whole.
    pub(in crate::semantic) fn reject_discarded_unhandled(
        &self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if matches!(expression, Expr::Case { .. } | Expr::If { .. })
            || self.value_tail_spans.contains(&span_key(expression))
        {
            return Ok(());
        }
        let Some(carrier) = self.unhandled_carrier(expression) else { return Ok(()) };
        let callee = match expression {
            Expr::Call { callee, .. } => Some(callee.clone()),
            _ => None,
        };
        let try_compatible = callee.is_some() && self.try_is_compatible(expression);
        Err(SemanticError {
            kind: SemanticErrorKind::UnhandledValueIgnored(UnhandledValue {
                carrier,
                callee,
                try_compatible,
                unused_binding: None,
            }),
            span: expression_span(expression),
        })
    }

    /// REQ-TYPE-0018: whether `?` can propagate `expression` from the enclosing verb: both are a
    /// `Result` and they have the same error type. The rule of `validate_try_expression`, which
    /// the fix of a discarded `Result` offers `?` by (REQ-TYPE-0021).
    pub(crate) fn try_is_compatible(&self, expression: &Expr) -> bool {
        let (Some(expected), Some(operand)) =
            (self.current_return_type_name.as_ref(), self.enum_type_application(expression))
        else {
            return false;
        };
        expected.name == "Result"
            && expected.arguments.len() == 2
            && operand.name == "Result"
            && operand.arguments.len() == 2
            && canonical_type_name(&expected.arguments[1])
                == canonical_type_name(&operand.arguments[1])
    }

    /// Whether `expression` is a call that is the value of its block (REQ-TYPE-0019).
    pub(in crate::semantic) fn is_value_tail_call(&self, expression: &Expr) -> bool {
        matches!(expression, Expr::Call { .. })
            && self.value_tail_spans.contains(&span_key(expression))
    }

    /// Records that the expression `tail` is the value of its block (REQ-TYPE-0019).
    pub(in crate::semantic) fn mark_value_tail(&mut self, tail: &Expr) {
        self.value_tail_spans.insert(span_key(tail));
    }

    pub(super) fn unhandled_carrier(&self, expression: &Expr) -> Option<UnhandledCarrier> {
        let type_name = self.resolved_type_name(expression)?;
        match canonical_type_name(&type_name).split('[').next()? {
            "Result" => Some(UnhandledCarrier::Result),
            "Option" => Some(UnhandledCarrier::Option),
            _ => None,
        }
    }

    /// REQ-TYPE-0020: `drop(value);` evaluates the value and releases it like the drop of a
    /// binding. The discard is explicit, so the value counts as used for `E1120`, and a call that
    /// has no value is rejected like any other use of it.
    /// REQ-VIEW-0091, REQ-VIEW-0059, REQ-CLEAN-0063: an `abs` view (a `raw_slice` result, a verb's
    /// `abs` result) owns nothing, so it is rejected with the `E1008` of the drop of an `abs`
    /// binding.
    pub(super) fn visit_explicit_discard(&mut self, operand: &Expr) -> Result<(), SemanticError> {
        let previous = std::mem::replace(&mut self.expression_value_consumed, true);
        let result = self.visit_expression(operand);
        self.expression_value_consumed = previous;
        result?;
        if let Some(name) = self.abs_view_result(operand) {
            return Err(SemanticError {
                kind: SemanticErrorKind::DropBorrow { name },
                span: expression_span(operand),
            });
        }
        self.release_dropped_value(operand);
        Ok(())
    }
}

fn span_key(expression: &Expr) -> (usize, usize) {
    let span = expression_span(expression);
    (span.start, span.end)
}
