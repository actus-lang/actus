use crate::ast::{Expr, Place};
use crate::lexer::SourceSpan;

use super::super::errors::SemanticError;
use super::Analyzer;

impl Analyzer {
    /// Visits `target op= value`. REQ-CG-0048: the target read as the left operand of the
    /// operator is the place itself, so the operand has the identity of the place. REQ-CG-0079: the place
    /// has its record before the operator is judged with it.
    pub(super) fn visit_compound_assignment(
        &mut self,
        target: &Place,
        operator: crate::ast::CompoundAssignmentOp,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.note_guard_assignment(target);
        let binary_operator = operator.binary_operator();
        match target {
            Place::Binding { name, span: target_span, id } => {
                self.reject_constant_assignment(name, *target_span)?;
                let binding = self.binding(name, span)?;
                self.ensure_mutable(binding, name, span)?;
                self.reject_write_to_pending_loan(binding, "", span)?;
                self.record_place(target);
                let left = Expr::Identifier { name: name.clone(), span, id: *id };
                let expected = self.integer_place_type(&left);
                self.visit_expression_with_expected(value, expected.as_ref())?;
                self.validate_binary_operator(binary_operator, &left, value)
            }
            Place::Field { object, field, id, .. } => {
                let object_expression = object.to_expr();
                let left = Expr::FieldAccess {
                    object: Box::new(object_expression.clone()),
                    field: field.clone(),
                    resolved_type: None,
                    span,
                    id: *id,
                };
                self.precheck_compound_operands(binary_operator, &left, value)?;
                let placed = self.validate_field_assignment(&object_expression, field, value, span);
                self.compound_place_result(placed, binary_operator, &left, value)?;
                self.record_place(target);
                self.validate_binary_operator(binary_operator, &left, value)
            }
            Place::Index { target, index, id, .. } => {
                let target_expression = target.to_expr();
                let left = Expr::Index {
                    target: Box::new(target_expression.clone()),
                    index: index.clone(),
                    span,
                    id: *id,
                };
                self.precheck_compound_operands(binary_operator, &left, value)?;
                let placed = self.visit_index_assignment(&target_expression, index, value, span);
                self.compound_place_result(placed, binary_operator, &left, value)?;
                self.record_place(target);
                self.validate_binary_operator(binary_operator, &left, value)
            }
        }
    }

    /// The integer type of `place`, which an unsuffixed literal in the value
    /// assigned to it takes (ADR-0119, BUG-0151); `None` for any other type.
    fn integer_place_type(&self, place: &Expr) -> Option<crate::ast::TypeName> {
        let type_name = self.resolved_type_name(place)?;
        let canonical = crate::semantic::analyzer::canonical_type_name(&type_name);
        matches!(
            crate::ast::primitive_type(&canonical),
            Some(crate::ast::PrimitiveType::Integer { .. })
        )
        .then_some(type_name)
    }

    /// Settles the result of the place's own check of a compound assignment.
    /// The value of a conditional is typed by that check, so its mismatch with
    /// the operator is reported here (`E1140`) once the value is analysed,
    /// ahead of the place's plain mismatch (BUG-0151).
    fn compound_place_result(
        &self,
        placed: Result<(), SemanticError>,
        operator: crate::ast::BinaryOp,
        place: &Expr,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let Err(error) = placed else { return Ok(()) };
        if matches!(value, Expr::If { .. } | Expr::Case { .. })
            && self.expression_type_name(place).is_some()
            && self.expression_type_name(value).is_some()
        {
            self.validate_binary_operator(operator, place, value)?;
        }
        Err(error)
    }

    /// Reports a mixed-type compound assignment to a field or element as the
    /// operator error (`E1140`) before the place's own type check reports the
    /// same difference as a plain assignment mismatch. Silent when either
    /// type is unknown, so the place's own diagnostics stay in charge.
    fn precheck_compound_operands(
        &self,
        operator: crate::ast::BinaryOp,
        place: &Expr,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        // The value of a conditional is typed once the place has analysed it
        // (`compound_place_result`).
        if !matches!(value, Expr::If { .. } | Expr::Case { .. })
            && self.expression_type_name(place).is_some()
            && self.expression_type_name(value).is_some()
        {
            return self.validate_binary_operator(operator, place, value);
        }
        Ok(())
    }
}
