use crate::ast::{BinaryOp, Expr, HeldType, Place, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::analyzer::operator_validation::LeftOperand;

use super::super::errors::SemanticError;
use super::Analyzer;

impl Analyzer {
    /// Visits `target op= value`: the place is judged, then the value, which the place gives its
    /// type, and then the operator between the two.
    /// REQ-CG-0083
    pub(super) fn visit_compound_assignment(
        &mut self,
        target: &Place,
        operator: crate::ast::CompoundAssignmentOp,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.note_guard_assignment(target);
        let operator = operator.binary_operator();
        match target {
            Place::Binding { name, span: target_span, .. } => {
                self.reject_constant_assignment(name, *target_span)?;
                let binding = self.binding(name, span)?;
                self.ensure_mutable(binding, name, span)?;
                self.reject_write_to_pending_loan(binding, "", span)?;
                self.record_place(target);
                let held = self.recorded(target.id()).and_then(NodeYield::named_type);
                let expected = held.map(|held| self.spelled(held, *target_span));
                self.visit_assigned_value(Some(operator), expected.as_ref(), value)?;
                self.judge_assigned_operator(operator, held, value, span)
            }
            Place::Field { object, field, .. } => self.validate_field_assignment(
                (&object.to_expr(), field),
                Some(operator),
                value,
                span,
            ),
            Place::Index { target, index, .. } => {
                self.visit_index_assignment((&target.to_expr(), index), Some(operator), value, span)
            }
        }
    }

    /// Visits the value of an assignment, plain or by `operator`, to a place of the type `place`,
    /// which gives a number its type. A count below zero is no count, whatever type it would take.
    /// REQ-CG-0083, REQ-TYPE-0088
    pub(in crate::semantic) fn visit_assigned_value(
        &mut self,
        operator: Option<BinaryOp>,
        place: Option<&TypeName>,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        if let Some((operator, place)) = operator.zip(place)
            && value.is_plain_integer_literal()
        {
            self.reject_count_below_zero(operator, value, &place.name)?;
        }
        self.visit_expression_with_expected(value, place)
    }

    /// Judges the operator of a compound assignment, which computes what the place receives from
    /// what the place, of the type `place`, holds and from `value`. The place receives a value of
    /// its own type, so `value` is judged by the operator alone. A conditional whose every arm leaves
    /// hands nothing over, so the operator has no second operand to judge, whatever number the place
    /// holds.
    /// REQ-CG-0083, REQ-CG-0084, REQ-TYPE-0077
    pub(in crate::semantic) fn judge_assigned_operator(
        &self,
        operator: BinaryOp,
        place: Option<HeldType>,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if value.arms_always_leave() && place.is_some_and(HeldType::is_integer) {
            return Ok(());
        }
        self.validate_binary_operator(operator, LeftOperand::place(place, span), value)
    }
}
