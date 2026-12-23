use crate::ast::{BindingOrigin, Block, Expr, Place, Role, Stmt, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;

use super::super::errors::{RealtimeError, SemanticError, SemanticErrorKind};
use super::{Analyzer, type_name_text_contains_float};

impl Analyzer {
    /// REQ-TYPE-0019: a discard belongs to the expression of an expression statement, so the
    /// statements of a block never inherit the enclosing statement's discard; each statement
    /// that discards a value sets it again for its own expression.
    /// REQ-VIEW-0099: a view held by a value that an expression statement discards ends with it.
    pub(crate) fn visit_block(&mut self, block: &Block) -> Result<(), SemanticError> {
        let discarded = std::mem::replace(&mut self.discarded_expression, false);
        let result = block.statements.iter().try_for_each(|statement| {
            let mark = self.next_borrow_id;
            self.visit_statement(statement)?;
            self.record_statement(statement);
            if let Stmt::Expression { span, .. } = statement {
                self.end_temporary_view_borrows(mark, *span);
            }
            Ok(())
        });
        self.discarded_expression = discarded;
        result
    }

    /// REQ-CG-0048: an `if` statement is visited as the `if` expression it is, with its identity.
    fn visit_statement(&mut self, statement: &Stmt) -> Result<(), SemanticError> {
        match statement {
            Stmt::OwnerDecl {
                origin, role, name, ty, resolved_type, initializer, span, ..
            } => {
                if (self.current_realtime || self.current_deterministic)
                    && ty.as_ref().is_some_and(|name| type_name_text_contains_float(name))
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
                    span: *span,
                    id: *id,
                };
                self.visit_if_statement(&expression)
            }
            Stmt::Return { value, span, .. } => self.visit_return(value, *span),
            Stmt::Loop(block) => self.visit_loop(block),
            Stmt::ForRange { binding, start, end, body, span, .. } => {
                self.visit_for_range(binding, start, end, body, *span)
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
                self.visit_assignment(name, value, span)
            }
            Place::Field { object, field, .. } => {
                let object = object.to_expr();
                self.validate_field_assignment(&object, field, value, span)
            }
            Place::Index { target, index, .. } => {
                let target = target.to_expr();
                self.visit_index_assignment(&target, index, value, span)
            }
        }
    }

    /// Analyses `name = value`. A binding whose value was moved or dropped is
    /// accepted like a live one and is active again afterwards, without a
    /// release of the old value (`replace_owned_value`).
    /// REQ-OWN-0049, REQ-CLEAN-0055: assignment revives a moved or dropped binding.
    /// REQ-OWN-0050: the join of branches is still checked by the branch analysis, not here.
    fn visit_assignment(
        &mut self,
        name: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let index = self.binding(name, span)?;
        let mark = self.next_borrow_id;
        self.ensure_assignable(index, name, span)?;
        self.reject_write_to_pending_loan(index, "", span)?;
        self.ensure_arena_references_inactive(index, name, span)?;
        self.ensure_placed_owners_ended(index, span)?;
        self.reject_void_value(value)?;
        // The binding's type is the expected type of the value, so a
        // conditional of unsuffixed literals takes it (ADR-0119).
        let expected = self.binding_type_names.get(&index).cloned();
        self.visit_expression_with_expected(value, expected.as_ref())?;
        self.validate_binding_assignment(index, name, value, span)?;
        self.move_aggregate_assignment_source(name, value, span)?;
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
        self.plan_try_unwind(value);
        self.replace_owned_value(index, keeps_storage, span);
        Ok(())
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
        if !self.moves_as_owned_value(value) {
            return Ok(());
        }
        self.reject_view_as_owner(value, span)?;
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

    /// REQ-COPY-0008: whether an expression is a move-only aggregate, whatever the
    /// spelling of its type.
    pub(in crate::semantic) fn is_move_only_aggregate(&self, expression: &Expr) -> bool {
        if matches!(expression, Expr::Constructor { arguments, .. } if arguments.is_empty()) {
            return false;
        }
        let Some(type_name) = self.expression_type_name(expression) else { return false };
        // A generic instance such as `Array[Int, 4]` or `Option[Buffer]` is
        // move-only like its declaration, so only the head of the name counts.
        let head = type_name.split('[').next().unwrap_or(&type_name);
        matches!(head, "Buffer" | "Arena" | "Array" | crate::ast::BOXED_TYPE_NAME)
            || self.struct_types.contains_key(head)
            || self.enum_types.contains_key(head)
            || self.pack_types.contains_key(head)
    }

    /// Whether `expression` moves when an owning place takes it: a move-only aggregate, or a
    /// value whose type is a type parameter of the generic verb, which is checked once for the
    /// worst case, an aggregate that holds a resource (ADR-0126).
    /// REQ-OWN-0037, REQ-OWN-0029, REQ-OWN-0083, BUG-0238
    pub(in crate::semantic) fn moves_as_owned_value(&self, expression: &Expr) -> bool {
        self.is_move_only_aggregate(expression)
            || self.expression_type_name(expression).is_some_and(|type_name| {
                self.is_participant_parameter(&type_name)
                    && !self.is_const_generic_parameter(&type_name)
            })
    }

    /// A local binding cannot have the `ins` role: `ins` is an exclusive loan
    /// that lasts for one call, so only a parameter and a call-site argument
    /// can hold it. REQ-VIEW-0090.
    fn reject_instrument_binding(
        role: &Role,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if *role != Role::Ins {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidBindingRole {
                name: name.to_owned(),
                role: "ins".to_owned(),
            },
            span,
        })
    }

    fn visit_owner_decl(
        &mut self,
        (origin, role, name): (BindingOrigin, &Role, &str),
        declared_type: Option<&TypeName>,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        Self::reject_instrument_binding(role, name, span)?;
        let mut declared_type_name = declared_type.cloned();
        if let Some(type_name) = &mut declared_type_name {
            self.normalize_array_capacities(type_name)?;
        }
        self.validate_owner_initializer(initializer, declared_type_name.as_ref())?;
        let generated = origin == BindingOrigin::Analysis;
        // A step that takes a view out of an `Option` or a `Result` observes it.
        let role = if generated && self.is_view_value(initializer) { &Role::Abs } else { role };
        let binding_type =
            self.resolve_binding_type(declared_type_name.as_ref(), initializer, span)?;
        self.validate_owner_binding(role, name, declared_type_name.as_ref(), initializer, span)?;
        self.initialize_owner_binding(role, initializer, span)?;
        let binding_index = self.bind_owner_binding(role, name, binding_type, span)?;
        self.model.bindings[binding_index].origin = origin;
        if generated {
            let written = crate::semantic::methods::written_label(initializer);
            self.written_names.insert(binding_index, written);
        }
        self.record_owner_metadata(
            role,
            name,
            declared_type_name.as_ref(),
            initializer,
            binding_index,
            span,
        )?;
        self.record_held_value(role, initializer, binding_index)?;
        self.record_owner_type_links(name, declared_type_name, initializer, span)?;
        self.register_unhandled_candidate(role, name, binding_index, initializer, span);
        Ok(())
    }

    fn validate_owner_initializer(
        &mut self,
        initializer: &Expr,
        declared_type: Option<&crate::ast::TypeName>,
    ) -> Result<(), SemanticError> {
        self.visit_expression_with_expected(initializer, declared_type)?;
        self.plan_try_unwind(initializer);
        Ok(())
    }

    /// REQ-STD-0020: an `abs` binding may observe the contents of a box.
    fn validate_owner_binding(
        &mut self,
        role: &Role,
        name: &str,
        declared_type: Option<&crate::ast::TypeName>,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let views_box = *role == Role::Abs
            && declared_type.is_some_and(|ty| self.views_boxed_contents(ty, initializer));
        if !views_box {
            self.validate_declared_initializer(name, declared_type, initializer, span)?;
        }
        self.validate_arena_provenance_for_binding(name, initializer, span)
    }

    /// REQ-OWN-0024: binding an owned aggregate to an `erg` binding moves its source.
    fn initialize_owner_binding(
        &mut self,
        role: &Role,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if *role == Role::Erg {
            // A struct or enum read from a field moves by its field path.
            self.consume_owned_source(initializer, span, OwnershipCause::Binding)?;
        }
        if *role == Role::Abs {
            self.register_borrow(initializer, span)?;
        }
        Ok(())
    }

    fn bind_owner_binding(
        &mut self,
        role: &Role,
        name: &str,
        binding_type: Option<crate::ast::BuiltinType>,
        span: SourceSpan,
    ) -> Result<usize, SemanticError> {
        self.bind(role.clone(), name.to_owned(), binding_type, span)?;
        self.binding(name, span)
    }

    fn record_owner_metadata(
        &mut self,
        role: &Role,
        name: &str,
        declared_type: Option<&crate::ast::TypeName>,
        initializer: &Expr,
        binding_index: usize,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.record_binding_type(role, binding_index, declared_type, initializer, span);
        self.record_binding_provenance(binding_index, initializer)?;
        self.record_arena_binding(binding_index);
        self.record_origin_binding(role, name, initializer, span)
    }

    /// Gives an `Arena` binding a fresh arena provenance, whether its type was
    /// declared or inferred from the initializer. An arena moved from another
    /// owner keeps the provenance of that arena.
    pub(in crate::semantic) fn record_arena_binding(&mut self, index: usize) {
        if self.binding_holds_arena(index) && !self.binding_arena_provenance.contains_key(&index) {
            let provenance = self.next_arena_id;
            self.next_arena_id += 1;
            self.binding_arena_provenance.insert(index, provenance);
            self.arena_scope_depth.insert(provenance, self.binding_scope_depth[&index]);
        }
    }

    fn record_origin_binding(
        &mut self,
        role: &Role,
        name: &str,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if *role != Role::Abs {
            return Ok(());
        }
        let index = self.binding(name, span)?;
        self.observe_in_binding(index, initializer, span)
    }

    fn record_owner_type_links(
        &mut self,
        name: &str,
        declared_type: Option<crate::ast::TypeName>,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.record_initializer_struct_type(name, initializer, span)?;
        self.record_initializer_pack_type(name, initializer, span)?;
        if let Some(type_name) = declared_type {
            self.record_struct_binding(name, &type_name, span)?;
            self.record_enum_binding(name, &type_name, span)
        } else {
            self.record_initializer_enum_type(name, initializer, span)
        }
    }

    pub(in crate::semantic) fn plan_try_unwind(&mut self, expression: &Expr) {
        if let Expr::Try { span, .. } = expression {
            self.plan_return_unwind(*span);
        }
    }

    /// REQ-VIEW-0034: values of two arenas cannot be mixed. REQ-VIEW-0032: an arena-derived value
    /// cannot outlive its arena.
    /// REQ-VIEW-0073: an arena reference cannot be stored in a binding that outlives its arena.
    fn validate_arena_provenance_for_binding(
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
            return self.visit_explicit_discard(operand);
        }
        self.visit_expr_statement(expression)?;
        self.release_discarded_value(expression, span);
        Ok(())
    }

    /// REQ-CG-0055: a literal that is a statement is received by no place and is recorded as an `Int`.
    /// REQ-OWN-0118, REQ-DIAG-0033: a statement that ends an arm as the value of that arm is
    /// handed on by the conditional when its value is taken: a place of the type `Void` is
    /// nothing to hand on (E1141), in an arm of an `if` as in an arm of a `case`.
    fn visit_expr_statement(&mut self, expression: &Expr) -> Result<(), SemanticError> {
        let previous = self.discarded_expression;
        let previous_consumed = self.expression_value_consumed;
        let span = expression.span();
        // A call and a conditional report what they are themselves.
        let place = !matches!(expression, Expr::Call { .. } | Expr::If { .. } | Expr::Case { .. });
        let ends_arm = self.value_tail_spans.contains(&(span.start, span.end));
        let handed_on = place && !self.conditional_value_dropped && ends_arm;
        // The tail of an arm whose value is used is that value, for a verb marked
        // `meta must_use` as for a `Result`; a `case` or an `if` tail checks its own arms.
        self.discarded_expression = !self.is_value_tail_call(expression);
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
        // A bare literal statement, such as the tail of an `if` branch, is an `Int`.
        self.validate_default_integer_literal(expression)?;
        if !ends_arm {
            // No place receives the literal. The conditional records the value of an arm.
            self.settle_literal(expression, None);
        }
        // The failure exit of a `?` statement is planned under the span of
        // the `?` expression, as every other `?` exit is (ADR-0125).
        self.plan_try_unwind(expression);
        Ok(())
    }
}
