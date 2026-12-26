use crate::ast::{BinaryOp, Expr, HeldType, Place, PrimitiveType, TypeName, primitive_type};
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
                // A literal in the value takes the type of the number that the place holds; without
                // it the literal is an `Int` (ADR-0119).
                let expected = held.map(|held| self.spelled(held, *target_span));
                let expected = expected.filter(|expected| {
                    matches!(primitive_type(&expected.name), Some(PrimitiveType::Integer { .. }))
                });
                self.visit_expression_with_expected(value, expected.as_ref())?;
                self.validate_binary_operator(operator, LeftOperand::place(held, span), value)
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

    /// Judges the operator of a compound assignment, which computes what the place receives from
    /// what the place, of the type `place`, holds and from `value`. An assignment has no operator:
    /// the place receives the value.
    /// REQ-CG-0083
    pub(in crate::semantic) fn judge_assigned_operator(
        &self,
        operator: Option<BinaryOp>,
        place: &TypeName,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(operator) = operator else { return Ok(()) };
        let place = LeftOperand::place(HeldType::of(place).ok(), span);
        self.validate_binary_operator(operator, place, value)
    }
}
