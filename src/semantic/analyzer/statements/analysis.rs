use crate::ast::{Block, Expr, HeldType, Holding, Place, Stmt, TypeName};
use crate::lexer::SourceSpan;
use crate::parser::expression_span;
use crate::semantic::OwnershipCause;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::resolutions::LanguageAction;
use crate::semantic::types::canonical_type_name;
use crate::semantic::views::branch_arms;

use super::super::errors::{RealtimeError, SemanticError, SemanticErrorKind};
use super::{Analyzer, type_contains_float};

impl Analyzer {
    /// REQ-TYPE-0019: a discard belongs to the expression of an expression statement, so the
    /// statements of a block never inherit the enclosing statement's discard; each statement
    /// that discards a value sets it again for its own expression.
    /// REQ-VIEW-0099: a view held by a value that an expression statement discards ends with it.
    /// REQ-TYPE-0063: the place that receives the value of an arm receives nothing of the
    /// statements before it, so its type reaches the statement that is that value alone, and the
    /// steps that the value was made in (REQ-TYPE-0079).
    pub(crate) fn visit_block(&mut self, block: &Block) -> Result<(), SemanticError> {
        let discarded = std::mem::replace(&mut self.discarded_expression, false);
        let expected = self.expected_expression_type.take();
        let last = block.statements.len().saturating_sub(1);
        let result = block.statements.iter().enumerate().try_for_each(|(index, statement)| {
            let mark = self.next_borrow_id;
            let is_value = index == last && self.is_arm_value(statement);
            self.expected_expression_type = if is_value {
                expected.clone()
            } else {
                let ends = block.statements.last().is_some_and(|tail| self.is_arm_value(tail));
                let arm = expected.as_ref().filter(|_| ends);
                self.step_type(statement, &block.statements[index + 1..], arm)
            };
            self.visit_statement(statement)?;
            self.record_statement(statement);
            if let Stmt::Expression { span, .. } = statement {
                self.end_temporary_view_borrows(mark, *span);
            }
            Ok(())
        });
        self.discarded_expression = discarded;
        self.expected_expression_type = expected;
        result
    }

    /// Whether `statement`, which ends an arm, is the value of that arm.
    /// REQ-TYPE-0019, REQ-OWN-0111
    fn is_arm_value(&self, statement: &Stmt) -> bool {
        match statement {
            Stmt::Expression { expression, .. } => {
                self.nodes.value_tails.contains(&expression.id())
            }
            Stmt::If { id, .. } => self.nodes.valued_if_tails.contains(id),
            _ => false,
        }
    }

    /// REQ-CG-0048: an `if` statement is visited as the `if` expression it is, with its identity.
    fn visit_statement(&mut self, statement: &Stmt) -> Result<(), SemanticError> {
        match statement {
            Stmt::OwnerDecl { origin, role, name, resolved_type, initializer, span, .. } => {
                if (self.current_realtime || self.current_deterministic)
                    && resolved_type.as_ref().is_some_and(type_contains_float)
                {
                    return Err(SemanticError {
                        kind: if self.current_deterministic {
                            SemanticErrorKind::DeterministicFloatingPoint
                        } else {
                            SemanticErrorKind::Realtime(RealtimeError::FloatingPoint)
                        },
                        span: *span,
                    });
                }
                let declaration = (*origin, role, name.as_str());
                self.visit_owner_decl(declaration, resolved_type.as_ref(), initializer, *span)
            }
            Stmt::Assignment { target, value, span, .. } => {
                self.visit_place_assignment(target, value, *span)
            }
            Stmt::CompoundAssignment { target, operator, value, span, .. } => {
                self.visit_compound_assignment(target, *operator, value, *span)
            }
            Stmt::Expression { expression, span, .. } => {
                self.visit_expression_statement(expression, *span)
            }
            Stmt::If { condition, then_branch, else_branch, span, id } => {
                let expression = Expr::If {
                    condition: Box::new(condition.clone()),
                    then_branch: then_branch.clone(),
                    else_branch: else_branch.clone(),
                    reads: 0,
                    span: *span,
                    id: *id,
                };
                self.visit_if_statement(&expression)
            }
            Stmt::Return { value, span, .. } => self.visit_return(value, *span),
            Stmt::Loop(block) => self.visit_loop(block),
            Stmt::ForRange { binding, start, end, body, .. } => {
                self.visit_for_range(binding, start, end, body)
            }
            Stmt::ForArray { binding, collection, body, span, .. } => {
                self.visit_for_array(binding, collection, body, *span)
            }
            Stmt::Break { span, .. } => self.visit_loop_control(true, *span),
            Stmt::Continue { span, .. } => self.visit_loop_control(false, *span),
            Stmt::Drop { name, span, .. } => self.drop_binding(name, *span),
            Stmt::Block(block) => self.visit_nested_block(block),
        }
    }

    fn visit_place_assignment(
        &mut self,
        target: &Place,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.note_guard_assignment(target);
        match target {
            Place::Binding { name, span: target_span, .. } => {
                self.reject_constant_assignment(name, *target_span)?;
                self.visit_assignment((target, name), value, span)
            }
            Place::Field { object, field, .. } => {
                self.validate_field_assignment((&object.to_expr(), field), None, value, span)
            }
            Place::Index { target, index, .. } => {
                self.visit_index_assignment((&target.to_expr(), index), None, value, span)
            }
        }
    }

    /// Analyses `name = value`, where `target` is the place `name`. A binding whose value was moved or dropped is
    /// accepted like a live one and is active again afterwards, without a
    /// release of the old value (`replace_owned_value`).
    /// REQ-OWN-0049, REQ-CLEAN-0055: assignment revives a moved or dropped binding.
    /// REQ-OWN-0050: the join of branches is still checked by the branch analysis, not here.
    /// REQ-OWN-0129: the binding owns what it is given.
    fn visit_assignment(
        &mut self,
        (target, name): (&Place, &str),
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let index = self.binding(name, span)?;
        let mark = self.next_borrow_id;
        self.ensure_assignable(index, name, span)?;
        self.reject_write_to_pending_loan(index, "", span)?;
        self.ensure_arena_references_inactive(index, name, span)?;
        self.ensure_placed_owners_ended(index, span)?;
        self.record_place(target);
        // The binding's type is the expected type of the value, so a
        // conditional of unsuffixed literals takes it (ADR-0119).
        let expected = self.binding_type_names[&index].clone();
        self.visit_expression_with_expected(value, Some(&expected))?;
        self.validate_named_value_type(name, &expected, value, span)?;
        self.move_aggregate_assignment_source(name, value, span)?;
        self.reject_observed_part(name, Some(&expected), value, span)?;
        self.record_owned_value(value);
        self.validate_arena_provenance_target(index, name, value, span)?;
        self.check_local_arena_assignment(index, name, value, span)?;
        let replaced_arena = self.binding_arena_provenance.get(&index).copied();
        self.record_binding_provenance(index, value)?;
        self.end_views_of_replaced(index, mark, span);
        let mut keeps_storage = false;
        if self.binding_holds_arena(index) {
            keeps_storage = self.give_arena((index, name), value, span)?;
            self.replace_arena(index, replaced_arena);
        }
        self.plan_try_unwind(value)?;
        self.replace_owned_value(index, keeps_storage, span)
    }

    /// Moves the source of a move-only value that an assignment stores into the owner
    /// `destination`. REQ-VIEW-0091, REQ-VIEW-0059, REQ-VIEW-0094, REQ-OWN-0005: an `abs` view or a
    /// `ref` borrow is not such a source. REQ-OWN-0037, BUG-0238: a value of a type parameter's
    /// type moves too.
    fn move_aggregate_assignment_source(
        &mut self,
        destination: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), super::super::errors::SemanticError> {
        let mut arms = Vec::new();
        branch_arms(value, None, &mut arms);
        let moves = |arm: &Expr| {
            self.type_of(arm).is_some_and(|held| self.is_moved_type(held, expression_span(arm)))
        };
        if arms.iter().any(|(arm, _)| moves(arm)) {
            self.reject_view_as_owner(value, span)?;
        }
        if !self.moves_as_owned_value(value) {
            return Ok(());
        }
        if let Expr::Identifier { name, .. } = value
            && name == destination
        {
            return Err(super::super::errors::SemanticError {
                kind: super::super::errors::SemanticErrorKind::SelfAssignment {
                    name: name.clone(),
                },
                span,
            });
        }
        if matches!(value, Expr::Index { .. }) {
            self.reject_move_out_of_view(value, span)?;
        }
        if matches!(value, Expr::Identifier { .. } | Expr::FieldAccess { .. }) {
            self.move_dat_argument(value, span, OwnershipCause::Assignment)?;
        }
        Ok(())
    }

    /// Whether `expression`, which the analysis has judged, moves when an owning place takes it:
    /// what it hands over is an owner of a type that is no scalar. The value of an enum variant
    /// without a payload, written by its name, was held by nobody.
    /// REQ-OWN-0037, REQ-OWN-0029, REQ-OWN-0083, REQ-COPY-0008, BUG-0238
    pub(in crate::semantic) fn moves_as_owned_value(&self, expression: &Expr) -> bool {
        !matches!(expression, Expr::Constructor { arguments, .. } if arguments.is_empty())
            && self.type_of(expression).is_some_and(|held| {
                held.holding == Holding::Owned && self.is_moved_type(held, expression.span())
            })
    }

    /// Whether an owner of the type `held` moves, as an owner of the same type that a binding, a
    /// field or a call takes does.
    /// REQ-OWN-0037, REQ-OWN-0137, REQ-COPY-0008, REQ-COPY-0032
    fn is_moved_type(&self, held: HeldType, span: SourceSpan) -> bool {
        let owned = TypeName { reference_role: None, ..self.spelled(held, span) };
        self.type_moves_on_store(&owned)
    }

    pub(in crate::semantic) fn plan_try_unwind(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        match expression {
            Expr::Try { span, .. } => self.plan_return_unwind(*span),
            _ => Ok(()),
        }
    }

    /// REQ-VIEW-0034: values of two arenas cannot be mixed. REQ-VIEW-0032: an arena-derived value
    /// cannot outlive its arena.
    /// REQ-VIEW-0073: an arena reference cannot be stored in a binding that outlives its arena.
    pub(super) fn validate_arena_provenance_for_binding(
        &self,
        name: &str,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let arenas = self.arena_provenances(expression);
        if arenas.len() > 1 {
            return Err(SemanticError {
                kind: super::super::errors::SemanticErrorKind::CrossArenaReference {
                    name: name.to_owned(),
                },
                span,
            });
        }
        if let Some(arena_id) = arenas.iter().next()
            && self.scopes.len() < *self.arena_scope_depth.get(arena_id).unwrap_or(&0)
        {
            return Err(SemanticError {
                kind: super::super::errors::SemanticErrorKind::ArenaReferenceEscape {
                    name: name.to_owned(),
                },
                span,
            });
        }
        Ok(())
    }

    /// REQ-VIEW-0034, REQ-VIEW-0032: as `validate_arena_provenance_for_binding`, for an assignment.
    /// REQ-VIEW-0073: an arena reference cannot be assigned to a place that outlives its arena.
    pub(crate) fn validate_arena_provenance_target(
        &self,
        binding_index: usize,
        name: &str,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let arenas = self.arena_provenances(expression);
        if arenas.len() > 1 {
            return Err(SemanticError {
                kind: super::super::errors::SemanticErrorKind::CrossArenaReference {
                    name: name.to_owned(),
                },
                span,
            });
        }
        if let Some(arena_id) = arenas.iter().next()
            && (self.is_ins_parameter(binding_index)
                || self.binding_scope_depth.get(&binding_index).copied().unwrap_or(0)
                    < *self.arena_scope_depth.get(arena_id).unwrap_or(&0))
        {
            return Err(SemanticError {
                kind: super::super::errors::SemanticErrorKind::ArenaReferenceEscape {
                    name: name.to_owned(),
                },
                span,
            });
        }
        Ok(())
    }

    /// An expression statement: the explicit discard `drop(call);` (REQ-TYPE-0020), or an
    /// expression whose value is dropped at the end of the statement (ADR-0125).
    fn visit_expression_statement(
        &mut self,
        expression: &Expr,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        if let Some(operand) = crate::ast::explicit_discard_operand(expression) {
            let Expr::Call { arguments, id, .. } = expression else {
                unreachable!("an explicit discard is a call")
            };
            self.record_action(*id, LanguageAction::Drop, &[], arguments);
            return self.visit_explicit_discard(operand);
        }
        self.visit_expr_statement(expression)?;
        self.release_discarded_value(expression, span);
        Ok(())
    }

    /// Judges the literal that a statement is. One that ends an arm as its value (`ends_arm`) takes
    /// the numeric type of the place that receives the conditional and has to fit it (E1068); any
    /// other one is an `Int`. `visit_block` gives the type of the place to no other statement.
    /// REQ-TYPE-0056, REQ-TYPE-0064
    fn validate_statement_literal(
        &self,
        statement: &Expr,
        ends_arm: bool,
    ) -> Result<(), SemanticError> {
        let received = self.expected_expression_type.as_ref().filter(|_| ends_arm);
        match received.filter(|place| literal_takes_type(&canonical_type_name(place), statement)) {
            Some(place) => self.validate_expected_literal(statement, place),
            None => self.validate_default_integer_literal(statement),
        }
    }

    /// REQ-CG-0055: a literal that is a statement is received by no place and is recorded as an `Int`.
    /// REQ-OWN-0118, REQ-DIAG-0033: a statement that ends an arm as the value of that arm is
    /// handed on by the conditional when its value is taken: a place of the type `Void` is
    /// nothing to hand on (E1141), in an arm of an `if` as in an arm of a `case`.
    fn visit_expr_statement(&mut self, expression: &Expr) -> Result<(), SemanticError> {
        let previous = self.discarded_expression;
        let previous_consumed = self.expression_value_consumed;
        // A call and a conditional report what they are themselves.
        let place = !matches!(expression, Expr::Call { .. } | Expr::If { .. } | Expr::Case { .. });
        let ends_arm = self.nodes.value_tails.contains(&expression.id());
        let handed_on = place && !self.conditional_value_dropped && ends_arm;
        // The tail of an arm whose value is used is that value, for a verb marked
        // `meta must_use` as for a `Result`, and for a `case` or an `if`, which checks its own arms.
        self.discarded_expression = !ends_arm;
        self.expression_value_consumed = false;
        self.drops_next_value = true;
        let result = self.visit_expression(expression);
        self.discarded_expression = previous;
        self.expression_value_consumed = previous_consumed;
        result?;
        if handed_on {
            self.reject_void_place_read(expression, false)?;
        }
        self.reject_discarded_unhandled(expression)?;
        self.validate_statement_literal(expression, ends_arm)?;
        if !ends_arm {
            // No place receives the literal. The conditional records the value of an arm.
            self.settle_literal(expression, None);
        }
        // The failure exit of a `?` statement is planned under the span of
        // the `?` expression, as every other `?` exit is (ADR-0125).
        self.plan_try_unwind(expression)
    }
}
