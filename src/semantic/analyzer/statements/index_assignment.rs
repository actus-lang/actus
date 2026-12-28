use crate::ast::{BinaryOp, Expr, HeldType, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;
use crate::semantic::structs::root_binding;
use crate::semantic::views::path_prefix;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;

impl Analyzer {
    /// Analyses the assignment `target[index] = value`: validates the element
    /// and the value, records the views the value adds to the array's owner
    /// (ADR-0046 2.3), and moves a struct, enum or resource into the element
    /// (ADR-0124). A compound assignment has an `operator`, which is judged after the value.
    /// REQ-CG-0083
    /// REQ-OWN-0123: the array is judged when the assignment acts. REQ-VIEW-0121: an element that
    /// is a view takes nothing from the owner of the value. REQ-VIEW-0098: so it takes no fresh owner.
    pub(super) fn visit_index_assignment(
        &mut self,
        (target, index): (&Expr, &Expr),
        operator: Option<BinaryOp>,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let mark = self.next_borrow_id;
        self.validate_index_assignment_owner(target)?;
        self.reject_write_to_pending_place(target, "", span)?;
        self.visit_expression(target)?;
        self.visit_expression(index)?;
        let element = self.validate_index_access(target, index)?;
        // Visit the value first: an explicit `copy` is typed by its operand.
        // The element type is the expected type, so a conditional of
        // unsuffixed literals takes it (ADR-0119).
        self.visit_assigned_value(operator, Some(&element), value)?;
        match operator {
            Some(operator) => {
                self.judge_assigned_operator(operator, HeldType::of(&element).ok(), value, span)?
            }
            None => self.validate_element_value(&element, value)?,
        }
        self.reject_local_arena_in_parameter_place(target, "[..]", value, span)?;
        self.replace_element_arena(target, &element, value, span)?;
        self.reject_move_out_of_view(value, super::super::validation::expression_span(value))?;
        self.record_place_views((target, None), &element, (value, mark))?;
        if element.reference_role == Some(Role::Abs) {
            let holder = format!("an element of `{}`", path_prefix(target));
            self.reject_fresh_owner_in_view(&element, value, holder)?;
        }
        if element.reference_role.is_none() {
            self.take_into_element(&element, value)?;
        }
        self.ensure_container_held(target)?;
        self.plan_try_unwind(value)?;
        self.replace_owned_element(target, &element, span);
        Ok(())
    }

    /// Gives `value` to an element of the type `element`, which owns what it holds: a struct, enum
    /// or resource moves into it (ADR-0124). A part that only observes is no source, and the type of
    /// the element judges it.
    /// REQ-OWN-0127
    fn take_into_element(&mut self, element: &TypeName, value: &Expr) -> Result<(), SemanticError> {
        let span = super::super::validation::expression_span(value);
        if !self.is_observed_part(value) && self.argument_moves_source(value, element) {
            self.consume_owned_source(value, span, OwnershipCause::ElementAssignment)?;
        }
        let Some((expected, found)) = self.observed_part_types(value) else { return Ok(()) };
        let kind = SemanticErrorKind::IndexedElementTypeMismatch { expected, found };
        Err(SemanticError { kind, span })
    }

    /// Checks the array `target` of an assignment to one of its elements: it starts from an owner
    /// that can be changed and that still holds the array, and no part on the way to it only
    /// observes.
    /// REQ-VIEW-0014, REQ-VIEW-0122, REQ-CG-0083
    fn validate_index_assignment_owner(&self, target: &Expr) -> Result<(), SemanticError> {
        if let Some((name, span)) = root_binding(target) {
            self.reject_constant_assignment(name, span)?;
            let binding = self.binding(name, span)?;
            self.ensure_part_writable(target, (binding, name), span)?;
        }
        self.reject_change_on_the_way_to(target)
    }

    /// Rejects a part of the place `target`, or `target` itself, that only observes or that no
    /// action writes.
    /// REQ-VIEW-0014, REQ-VIEW-0122
    fn reject_change_on_the_way_to(&self, target: &Expr) -> Result<(), SemanticError> {
        match target {
            Expr::FieldAccess { object, field, span, .. } => {
                self.reject_change_on_the_way_to(object)?;
                if let Some(pack) = self.place_pack_type(object) {
                    let Some(pack_field) = self.pack_field(&pack.name, field) else {
                        return Ok(());
                    };
                    if matches!(pack_field.role, Role::Abs) {
                        return Err(SemanticError {
                            kind: SemanticErrorKind::InvalidFieldAssignmentTarget {
                                field: field.clone(),
                            },
                            span: *span,
                        });
                    }
                }
                self.reject_change_of_observed_part(target, *span)
            }
            Expr::Index { target: array, span, .. } => {
                self.reject_change_on_the_way_to(array)?;
                self.reject_change_of_observed_part(target, *span)
            }
            _ => Ok(()),
        }
    }
}
