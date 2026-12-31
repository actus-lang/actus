use crate::ast::Expr;

use crate::semantic::NodeYield;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;

impl Analyzer {
    /// REQ-TYPE-0019, REQ-OWN-0017, BUG-0287: the discard of an expression statement belongs to
    /// the value of that statement alone: the expression itself, the inside of its grouping and
    /// the arms of the conditional it is. Every other expression is an operand, whose value the
    /// expression around it takes, so its arms are values.
    /// REQ-CG-0050: an expression that is accepted gets its record when its visit ends.
    pub(crate) fn visit_expression(&mut self, expression: &Expr) -> Result<(), SemanticError> {
        let dropped = std::mem::take(&mut self.drops_next_value);
        let previous = (self.call_value_dropped, self.conditional_value_dropped);
        (self.call_value_dropped, self.conditional_value_dropped) = (dropped, dropped);
        let discarded = self.discarded_expression;
        self.discarded_expression = discarded && passes_discard_on(expression);
        let result = self.visit_expression_node(expression, dropped).and_then(|()| {
            // The node is finished, in the scopes and at the place it stands in.
            self.settle(expression);
            self.reject_void_place_read(expression, dropped)
        });
        self.discarded_expression = discarded;
        (self.call_value_dropped, self.conditional_value_dropped) = previous;
        result
    }

    /// REQ-OWN-0118, REQ-DIAG-0033: a participant never has the type `Void`. An expression
    /// whose value an action takes (`dropped` is false) and whose type is `Void` reads a place
    /// that holds nothing, such as an element of an `Array[Void, N]`, a field of the type
    /// `Void` or the payload that `?` opens: there is nothing to bind, hand over or use (E1141).
    /// The call of a verb that returns nothing has the message that names the verb (REQ-OWN-0106).
    /// REQ-CG-0057: the instance of a generic verb that gives `Void` to a type parameter is no
    /// written program: its verb was held to the rule as it is written, and it is not rejected.
    pub(in crate::semantic::analyzer) fn reject_void_place_read(
        &self,
        expression: &Expr,
        dropped: bool,
    ) -> Result<(), SemanticError> {
        let place = matches!(
            expression,
            Expr::Identifier { .. }
                | Expr::FieldAccess { .. }
                | Expr::Index { .. }
                | Expr::Try { .. }
        );
        let read = place && !dropped && !self.instance_gives_void;
        if read && self.recorded(expression.id()) == Some(NodeYield::Nothing) {
            let span = crate::parser::expression_span(expression);
            return Err(SemanticError {
                kind: SemanticErrorKind::VoidPlace(crate::semantic::VoidPlaceFault::Read),
                span,
            });
        }
        Ok(())
    }

    /// Visits the inside of a grouping, which drops its value exactly when the
    /// grouping does.
    pub(crate) fn visit_grouped_expression(
        &mut self,
        expression: &Expr,
        dropped: bool,
    ) -> Result<(), SemanticError> {
        self.drops_next_value = dropped;
        self.visit_expression(expression)
    }

    /// Visits an operand: an expression whose value the expression or the statement around it
    /// takes. A consumed value is not discarded, so the arms of a conditional that stands
    /// there are values, whatever statement holds the operand.
    /// REQ-TYPE-0019, REQ-OWN-0017, BUG-0287
    /// REQ-TYPE-0063: the position that receives a value gives it its type. The operand is
    /// received here, by a position that names no type, so the type of the place that receives
    /// the expression around it does not reach the operand: a `case` or an `if` that is the
    /// operand of a cast, an index, a subject, a condition or `?` is not typed by the binding
    /// around it. An operand that leaves on every path hands nothing over: the position receives
    /// nothing, and the operand keeps the type expected of the expression around it.
    pub(crate) fn visit_consumed_expression(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if expression.always_leaves() {
            return self.visit_operand_of_one_type(expression);
        }
        let expected = self.expected_expression_type.take();
        let result = self.visit_operand_of_one_type(expression);
        self.expected_expression_type = expected;
        result
    }

    /// Visits an operand that has the type of the expression it is an operand of: an operand
    /// of an operator that computes a value of the type of its operands, and what a view is
    /// taken of. The type that the place expects of that expression is expected of the
    /// operand (REQ-TYPE-0063), so an arm of a conditional that stands there takes it.
    /// REQ-TYPE-0019, REQ-OWN-0017, BUG-0287
    pub(crate) fn visit_operand_of_one_type(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let previous = self.expression_value_consumed;
        let discarded = std::mem::replace(&mut self.discarded_expression, false);
        self.expression_value_consumed = true;
        let result = self.visit_expression(expression);
        self.expression_value_consumed = previous;
        self.discarded_expression = discarded;
        result
    }

    /// Visits an expression whose value is consumed and whose type is the
    /// declared `expected` type, so an unsuffixed integer literal and the
    /// arms of an `if` or `case` take that type (ADR-0119). It is an operand like the one of
    /// `visit_consumed_expression`.
    /// REQ-TYPE-0019, REQ-OWN-0017, BUG-0287
    pub(crate) fn visit_consumed_expression_with_expected(
        &mut self,
        expression: &Expr,
        expected: &crate::ast::TypeName,
    ) -> Result<(), SemanticError> {
        let previous = self.expression_value_consumed;
        let discarded = std::mem::replace(&mut self.discarded_expression, false);
        self.expression_value_consumed = true;
        let result = self.visit_expression_with_expected(expression, Some(expected));
        self.expression_value_consumed = previous;
        self.discarded_expression = discarded;
        result
    }
}

/// Whether the discard of a statement reaches into `expression`: a grouping and a conditional
/// are the value they hold or choose, and a call judges its own result and clears the discard
/// for its arguments. Any other expression takes the values of its operands.
/// REQ-TYPE-0019
fn passes_discard_on(expression: &Expr) -> bool {
    matches!(
        expression,
        Expr::Grouping { .. } | Expr::If { .. } | Expr::Case { .. } | Expr::Call { .. }
    )
}
