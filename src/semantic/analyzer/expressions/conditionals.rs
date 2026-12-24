use crate::ast::{Expr, IfBranch, PrimitiveType, Stmt, primitive_type};
use crate::semantic::OwnershipCause;
use crate::semantic::history::{OwnershipEventKind, Transition, end_of, start_of};

use super::super::errors::{
    BranchConstruct, Conditional, SemanticError, SemanticErrorKind, describe_ownership,
};
use super::Analyzer;
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::canonical_type_name;
use crate::semantic::analyzer::validation::expression_span;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::types::BlockValue;
use crate::semantic::views::ConditionalOrigin;

use crate::semantic::analyzer::arm_joins::{ArmEnd, BranchState};

impl Analyzer {
    pub(in crate::semantic::analyzer) fn visit_if_expression(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let Expr::If { condition, then_branch, else_branch, .. } = expression else {
            unreachable!("conditional visitor received a non-conditional expression")
        };
        self.visit_consumed_expression(condition)?;
        let condition_type =
            self.expression_type_name(condition).unwrap_or_else(|| "unknown".to_owned());
        if condition_type != "Bool" {
            return Err(SemanticError {
                kind: SemanticErrorKind::ConditionTypeMismatch { found: condition_type },
                span: expression_span(condition),
            });
        }
        self.visit_if_branches(expression, then_branch, else_branch.as_ref())?;
        // A statement `if` has no unterminated tail (the parser requires `;`),
        // so this only rejects the value of an `if` expression.
        self.reject_void_block_value(then_branch)?;
        if let Some(IfBranch::Block(block)) = else_branch {
            self.reject_void_block_value(block)?;
        }
        let used = !self.discarded_expression || self.expected_expression_type.is_some();
        self.validate_if_result(then_branch, else_branch.as_ref(), used, expression)?;
        self.record_if_result_type(then_branch, else_branch.as_ref(), expression)?;
        self.model.conditional_facts.push(super::super::model::ConditionalFact {
            span: expression_span(expression),
            condition_span: expression_span(condition),
            condition_type,
            then_type: block_tail_type(self, then_branch),
            else_type: else_branch.as_ref().and_then(|branch| match branch {
                IfBranch::Block(block) => block_tail_type(self, block),
                IfBranch::ElseIf(expression) => self.expression_type_name(expression),
            }),
        });
        Ok(())
    }

    /// Visits an `if` statement as the `if` that it is. An `if` statement discards the values
    /// of its arms.
    /// REQ-TYPE-0055, REQ-TYPE-0019, REQ-OWN-0111: one that ends an arm as the value of that
    /// arm hands the values of its arms to the place that receives the arm, so they are
    /// judged at the type that the place expects, as the arms of an `if` value are.
    pub(in crate::semantic::analyzer) fn visit_if_statement(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let expected = self.expected_expression_type.clone();
        if !self.ends_arm_as_value(expression) {
            self.expected_expression_type = None;
        }
        let dropped = !self.ends_arm_as_value(expression);
        let discarded = std::mem::replace(&mut self.discarded_expression, dropped);
        let result = self.visit_if_expression(expression);
        self.discarded_expression = discarded;
        self.expected_expression_type = expected;
        result
    }

    /// Whether `conditional` is an `if` statement that ends an arm as the value of that arm
    /// (REQ-OWN-0111), or an `else if` of one.
    fn ends_arm_as_value(&self, conditional: &Expr) -> bool {
        let span = expression_span(conditional);
        self.valued_if_tails.contains(&(span.start, span.end))
    }

    /// Analyses both branches of an `if` from the same starting state and
    /// joins their states. The value of a returned `if` leaves through each
    /// branch, so such a branch takes no part in the join (ADR-0125).
    /// REQ-OWN-0085: only the bindings declared before the `if` take part in the join.
    /// REQ-TYPE-0019: an `else if` continues the `if`, so its arms are values or discards as
    /// the arms of the `if` are; it is no operand.
    fn visit_if_branches(
        &mut self,
        expression: &Expr,
        then_branch: &crate::ast::Block,
        else_branch: Option<&IfBranch>,
    ) -> Result<(), SemanticError> {
        let returning = self.returned_arms == Some(expression_span(expression));
        if returning {
            self.returned_arms = None;
        }
        let span = expression_span(expression);
        if self.discarded_expression && !returning {
            // A statement or an arm of a `case` statement: nothing receives the value.
            self.unreceived_values.insert((span.start, span.end));
        }
        self.note_valued_arms(span, then_branch, else_branch);
        let initial_state = self.snapshot_binding_states();
        let binding_count = initial_state.len();
        let initial_apart = self.ended_apart.clone();
        let mut views = self.fork_held_views();
        let (then_returns, mut origin) = self.visit_branch_block(then_branch, returning)?;
        let leaves = then_returns || then_branch.always_leaves();
        self.end_held_views(&mut views, leaves, then_branch.span);
        let then_end = (self.arm_end(0, binding_count), leaves);
        let else_span = else_span(then_branch, else_branch);
        self.restore_for_else(&initial_state, else_span);
        self.ended_apart.clone_from(&initial_apart);
        let else_returns = match else_branch {
            Some(IfBranch::Block(block)) => {
                let (returns, yields) = self.visit_branch_block(block, returning)?;
                origin = origin.with(yields);
                returns
            }
            Some(IfBranch::ElseIf(nested)) => {
                if returning {
                    self.returned_arms = Some(expression_span(nested));
                }
                // An `else if` is the conditional it continues, not an operand: its arms are
                // values exactly when the arms of this `if` are.
                self.visit_expression(nested)?;
                origin = origin.with(self.conditional_origin(expression_span(nested)));
                returning
            }
            None => false,
        };
        let leaves = else_returns || else_branch.is_some_and(IfBranch::always_leaves);
        self.end_held_views(&mut views, leaves, else_span);
        self.join_held_views(views);
        self.record_conditional_origin(expression_span(expression), origin);
        let else_end = (self.arm_end(1, binding_count), leaves);
        self.join_if_states((&initial_state, initial_apart), then_end, else_end, expression)
    }

    /// The right operand of `&&` and `||` runs on one path only, so it is a
    /// branch: it must leave every owner of a resource in the state the path
    /// that skips it does, as the branches of an `if` must (E1061, ADR-0125);
    /// otherwise no exit could know whether to release it. A binding that
    /// owns no resource is released by no exit, so its state may differ.
    /// REQ-OWN-0018.
    pub(in crate::semantic::analyzer) fn visit_conditional_operand(
        &mut self,
        right: &Expr,
    ) -> Result<(), SemanticError> {
        let skipped = self.snapshot_binding_states();
        let views = self.fork_held_views();
        self.visit_operand_of_one_type(right)?;
        self.join_skipped_views(views);
        let acted = self.snapshot_binding_prefix(skipped.len());
        self.reject_conditional_release(&skipped, &acted, expression_span(right))
    }

    /// Rejects the path of an `&&` or an `||` that evaluates the right
    /// operand, when it leaves an owner of a resource in another state
    /// (`acted`) than the path that skips the operand does (`skipped`).
    /// REQ-OWN-0018
    fn reject_conditional_release(
        &self,
        skipped: &[BranchState],
        acted: &[BranchState],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        for (index, ((before, _), (after, _))) in skipped.iter().zip(acted).enumerate() {
            let binding = &self.model.bindings[index];
            let holds_resource = binding.ty == Some(crate::ast::BuiltinType::Buffer)
                || self
                    .binding_type_names
                    .get(&index)
                    .is_some_and(|type_name| self.type_holds_resource(type_name));
            if before != after && holds_resource {
                return Err(SemanticError {
                    kind: SemanticErrorKind::BranchStateMismatch {
                        name: self.written_name(index),
                        construct: BranchConstruct::ShortCircuit,
                        expected: describe_ownership(before).to_owned(),
                        found: describe_ownership(after).to_owned(),
                    },
                    span,
                });
            }
        }
        Ok(())
    }

    /// The state after an `&&` or an `||` whose right operand holds a `?` and
    /// which is written as an `if` (REQ-CLEAN-0046): the rule of the operator
    /// stays the one of REQ-OWN-0018, and a binding that owns no resource is in
    /// the state that the right operand leaves it in.
    fn join_operand_states(
        &self,
        before: &[BranchState],
        then_state: &[BranchState],
        else_state: &[BranchState],
        expression: &Expr,
    ) -> Result<Vec<BranchState>, SemanticError> {
        let span = expression_span(expression);
        self.reject_conditional_release(before, then_state, span)?;
        self.reject_conditional_release(before, else_state, span)?;
        let paths = before.iter().zip(then_state.iter().zip(else_state));
        Ok(paths
            .map(
                |(before, (then_state, else_state))| {
                    if then_state == before { else_state.clone() } else { then_state.clone() }
                },
            )
            .collect())
    }

    /// Analyses one branch block of an `if` in a scope of its own (ADR-0125).
    /// The value of the block, its unterminated tail, leaves the branch as
    /// the value of the `if`, so an owner named there is moved out before the
    /// branch releases what it still owns.
    ///
    /// When the `if` is the value of a `return` (`returning`), the branch
    /// leaves the verb where it ends: it gets an exit list of its own, under
    /// the span of the block, unless the verb returns a value and the
    /// branch's value is itself a returned `case` or `if`, whose arms get
    /// theirs. Returns whether the branch left the verb that way, so that it
    /// takes no part in the join after the `if`, and what its value observes.
    /// REQ-CLEAN-0003: the branch is a scope of its own. REQ-OWN-0017: the value of the branch
    /// moves out before the branch releases its owners, also when the branch ends an `if` that
    /// is the value of the arm it ends (BUG-0287).
    /// REQ-CLEAN-0098, REQ-TYPE-0019: a value that nothing receives is a discard, which is
    /// checked as one and released there.
    fn visit_branch_block(
        &mut self,
        block: &crate::ast::Block,
        returning: bool,
    ) -> Result<(bool, ConditionalOrigin), SemanticError> {
        self.enter_scope(block.span);
        let tail = block.statements.last();
        let nested = returning
            && match tail {
                Some(Stmt::Expression { expression, .. }) => {
                    self.returned_arms = crate::semantic::ownership::returned_arms_span(expression);
                    self.returned_arms.is_some()
                }
                Some(Stmt::If { span, .. }) => {
                    self.returned_arms = Some(*span);
                    true
                }
                _ => false,
            };
        // An unterminated tail, any tail of a returned `if`, and the tail of an `if` that is the
        // value of the arm that it ends (`note_valued_arms`) is the value of the branch, not a
        // discard (see `mark_value_tail`): the value leaves the branch in each case.
        let value = match tail {
            Some(Stmt::Expression { expression, span, .. }) => {
                let tail_span = expression_span(expression);
                let valued = self.valued_if_tails.contains(&(tail_span.start, tail_span.end));
                (returning || valued || span.end == tail_span.end).then_some((expression, *span))
            }
            _ => None,
        };
        // Nothing takes the value of an arm whose conditional has no receiver: it is a discard.
        if let Some((expression, _)) = value
            && !self.is_unreceived(expression)
        {
            self.mark_value_tail(expression);
        }
        self.visit_block(block)?;
        if let Some((expression, span)) = value {
            self.consume_value_tail(expression, span, OwnershipCause::BlockValue)?;
            self.release_unreceived(expression);
        }
        let leaves = returning && (nested || !block.always_leaves());
        if leaves && !nested {
            self.plan_return_unwind(block.span);
        }
        let origin = self.block_origin(block)?;
        self.leave_branch_scope(match tail {
            Some(Stmt::Expression { expression, .. }) => Some(expression),
            _ => None,
        });
        Ok((leaves, origin))
    }

    /// Starts the path of the `else` part of an `if` from the state before
    /// the `if`; the path that skips the `then` block starts there too.
    fn restore_for_else(&mut self, initial_state: &[BranchState], else_span: SourceSpan) {
        let else_start = Transition::new(
            OwnershipEventKind::Restored,
            OwnershipCause::BranchStart(BranchConstruct::If),
            start_of(else_span),
        );
        self.restore_binding_states(initial_state, &else_start);
    }

    /// REQ-OWN-0013: the paths of an `if` agree on the state of every binding before the join.
    /// REQ-OWN-0109, REQ-OWN-0111: an owner that the arms that stay end on some paths only is
    /// joined by `join_arms`. Each arm comes with whether it leaves (REQ-OWN-0097).
    fn join_if_states(
        &mut self,
        (initial_state, initial_apart): (
            &[BranchState],
            std::collections::BTreeMap<usize, Conditional>,
        ),
        (then_end, then_diverges): (ArmEnd, bool),
        (else_end, else_diverges): (ArmEnd, bool),
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let span = expression_span(expression);
        let joined = Transition::new(
            OwnershipEventKind::Joined,
            OwnershipCause::BranchJoin(BranchConstruct::If),
            end_of(span),
        );
        if !then_diverges && !else_diverges && expression.is_short_circuit() {
            let (then_state, else_state) = (&then_end.states, &else_end.states);
            let acted =
                self.join_operand_states(initial_state, then_state, else_state, expression)?;
            self.restore_binding_states(&acted, &joined);
        } else {
            let mut arms = Vec::new();
            arms.extend((!then_diverges).then_some(then_end));
            arms.extend((!else_diverges).then_some(else_end));
            match self.join_arms(&arms, Conditional::If, span)? {
                Some(states) => self.restore_binding_states(&states, &joined),
                None => {
                    self.restore_binding_states(initial_state, &joined);
                    self.ended_apart = initial_apart;
                }
            }
        }
        self.refreeze_holder_borrows(span);
        Ok(())
    }

    /// The branches of an `if` yield values of one type, and, where its value is `used`, every
    /// branch yields one, unless it leaves the verb or the loop.
    /// REQ-OWN-0097
    fn validate_if_result(
        &self,
        then_branch: &crate::ast::Block,
        else_branch: Option<&IfBranch>,
        used: bool,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if self.ends_arm_as_value(expression) {
            return self.validate_arm_value_if(then_branch, else_branch, expression);
        }
        let Some(else_branch) = else_branch else {
            if used {
                return Err(self.if_type_mismatch("value", "Void", expression));
            }
            return Ok(());
        };
        let then_type = block_tail_type(self, then_branch);
        let else_type = match else_branch {
            IfBranch::Block(block) => block_tail_type(self, block),
            IfBranch::ElseIf(nested) => self.expression_type_name(nested),
        };
        // A branch that leaves yields nothing.
        let missing = match (then_branch.always_leaves(), else_branch.always_leaves()) {
            (true, true) => return Ok(()),
            (true, false) => else_type.is_none(),
            (false, true) => then_type.is_none(),
            // A typed position reports at the use site that no branch yields a value.
            (false, false) if then_type.is_none() && else_type.is_none() => {
                self.expected_expression_type.is_none()
            }
            (false, false) if then_type == else_type => return Ok(()),
            (false, false) => {
                return Err(self.if_type_mismatch(
                    then_type.as_deref().unwrap_or("Void"),
                    else_type.as_deref().unwrap_or("Void"),
                    expression,
                ));
            }
        };
        match missing && used {
            true => Err(self.if_type_mismatch("value", "Void", expression)),
            false => Ok(()),
        }
    }

    /// REQ-TYPE-0055: the arms that stay of an `if` statement that ends an arm as the value
    /// of that arm hand over values of one type (E1025). An arm of it that hands nothing
    /// over, and an `if` without `else`, is reported by the conditional that receives the
    /// arm (REQ-TYPE-0054).
    fn validate_arm_value_if(
        &self,
        then_branch: &crate::ast::Block,
        else_branch: Option<&IfBranch>,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let Some(else_branch) = else_branch else { return Ok(()) };
        if then_branch.always_leaves() || else_branch.always_leaves() {
            return Ok(());
        }
        let then_type = block_tail_type(self, then_branch);
        let else_type = match else_branch {
            IfBranch::Block(block) => block_tail_type(self, block),
            IfBranch::ElseIf(nested) => self.expression_type_name(nested),
        };
        match (then_type, else_type) {
            (Some(then_type), Some(else_type)) if then_type != else_type => {
                Err(self.if_type_mismatch(&then_type, &else_type, expression))
            }
            _ => Ok(()),
        }
    }

    /// The type of the tail of an `if` arm. An unsuffixed literal takes the integer or the
    /// floating type that the `if` is declared to produce (ADR-0119, REQ-TYPE-0064).
    fn arm_tail_type(&self, expression: &Expr) -> Option<String> {
        if let Some(expected) = self.expected_expression_type.as_ref() {
            let name = canonical_type_name(expected);
            if literal_takes_type(&name, expression) {
                return Some(name);
            }
        }
        self.expression_type_name(expression)
    }

    /// Remembers the declared numeric type of an `if` value when one of its
    /// arms has it, so the type of the whole `if` is that type and not `Int` or `f64`.
    fn record_if_result_type(
        &mut self,
        then_branch: &crate::ast::Block,
        else_branch: Option<&IfBranch>,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let Some(expected) = self.expected_expression_type.clone() else { return Ok(()) };
        if expression.arms_always_leave() {
            // No arm yields a value, so none disagrees with the type of the place.
            let key = self.expression_cache_key(expression_span(expression));
            self.if_result_types.insert(key, expected);
            return Ok(());
        }
        let name = canonical_type_name(&expected);
        if !matches!(
            primitive_type(&name),
            Some(PrimitiveType::Integer { .. } | PrimitiveType::Float { .. })
        ) {
            return Ok(());
        }
        let arms = std::iter::once(then_branch).chain(match else_branch {
            Some(IfBranch::Block(block)) => Some(block),
            _ => None,
        });
        for arm in arms {
            if let Some(Stmt::Expression { expression: tail, .. }) = arm.statements.last()
                && literal_takes_type(&name, tail)
            {
                self.validate_expected_literal(tail, &expected)?;
            }
        }
        let else_type = else_branch.and_then(|branch| match branch {
            IfBranch::Block(block) => block_tail_type(self, block),
            IfBranch::ElseIf(nested) => self.expression_type_name(nested),
        });
        if block_tail_type(self, then_branch).or(else_type).as_deref() == Some(name.as_str()) {
            let key = self.expression_cache_key(expression_span(expression));
            self.if_result_types.insert(key, expected);
        }
        Ok(())
    }

    fn if_type_mismatch(&self, expected: &str, found: &str, expression: &Expr) -> SemanticError {
        SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: "if".to_owned(),
                parameter: "branches".to_owned(),
                expected: expected.to_owned(),
                found: found.to_owned(),
            },
            span: expression_span(expression),
        }
    }
}

/// The type of the value that ends `block`, an arm of an `if` ([`Analyzer::block_value`]).
/// REQ-TYPE-0019, REQ-OWN-0111
fn block_tail_type(analyzer: &Analyzer, block: &crate::ast::Block) -> Option<String> {
    match analyzer.block_value(block)? {
        BlockValue::Expression(expression) => analyzer.arm_tail_type(expression),
        BlockValue::If { then_branch, else_branch, span } => {
            analyzer.if_type_name(then_branch, else_branch, span)
        }
    }
}

/// The span of the `else` part of an `if`: its block or its nested `if`. An
/// `if` without one has the empty span at the end of its `then` block, where
/// the path that skips the block begins.
fn else_span(then_branch: &crate::ast::Block, else_branch: Option<&IfBranch>) -> SourceSpan {
    match else_branch {
        Some(IfBranch::Block(block)) => block.span,
        Some(IfBranch::ElseIf(nested)) => expression_span(nested),
        None => end_of(then_branch.span),
    }
}
