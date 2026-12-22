use crate::semantic::OwnershipCause;
use std::collections::BTreeSet;

use crate::ast::{Block, CaseBody, CaseBranch, Expr, IfBranch, Stmt, TypeName, primitive_type};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::analyzer::arm_joins::ArmEnd;
use super::diagnostics::{
    duplicate_pattern, is_wildcard, pattern_name, pattern_span, unreachable_pattern,
};
use super::errors::{BranchConstruct, Conditional, SemanticError, SemanticErrorKind};
use super::state::{AccessState, OwnershipState};
use crate::semantic::history::{OwnershipEventKind, Transition, end_of, start_of};
use crate::semantic::views::ConditionalOrigin;

/// What the arms of a `case` yield.
#[derive(Default)]
pub(super) struct ArmValue {
    /// The spelling of the type that the arms agree on.
    pub(super) name: Option<String>,
    /// That type as the first arm that has it gives it, with the identity of what it names.
    pub(super) agreed: Option<TypeName>,
    /// The spelling of the type of the first value, also when the arm writes a `;` after it.
    pub(super) written: Option<String>,
    /// That type as its arm gives it, with the identity of what it names.
    pub(super) first: Option<TypeName>,
}

impl ArmValue {
    /// The type of the value of the `case`. A place that declares the type `expected` receives
    /// a value of that type, held by the role of the place and not by one of the type. Without
    /// such a place it is the type that the arms agree on, or, when the value is used, the
    /// type of the first value that an arm writes.
    /// REQ-CLEAN-0048
    /// REQ-CG-0049: the type is the one that an arm gave, with the identity of what it names.
    /// It is never read back from the spelling of the type, so two declarations that are
    /// spelled alike stay two types.
    pub(super) fn yielded(self, expected: Option<&TypeName>, value_used: bool) -> Option<TypeName> {
        match expected {
            Some(expected) => Some(TypeName { reference_role: None, ..expected.clone() }),
            None if self.name.is_some() => self.agreed,
            None if value_used => self.first,
            None => None,
        }
    }
}

impl Analyzer {
    /// `case abs` freezes its subject for the case scope (REQ-VIEW-0005, REQ-VIEW-0007), `case dat`
    /// consumes it first (REQ-OWN-0008), every arm starts from the same snapshot (REQ-OWN-0007,
    /// REQ-OWN-0010) and the arms are joined by `join_arms`.
    pub(in crate::semantic) fn validate_case_patterns(
        &mut self,
        mode: crate::ast::CaseMode,
        subject: &Expr,
        branches: &[CaseBranch],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_pattern_coverage(subject, branches, span)?;
        let subject_type =
            self.expression_type_name(subject).unwrap_or_else(|| "unknown".to_owned());
        // The value of a returned `case` leaves through each arm (ADR-0125).
        let returning = self.returned_arms == Some(span);
        if returning {
            self.returned_arms = None;
        }
        self.enter_scope(span);
        match mode {
            crate::ast::CaseMode::Plain if is_plain_case_type(&subject_type) => {}
            crate::ast::CaseMode::Plain => self.borrow_case_subject(subject, span)?,
            crate::ast::CaseMode::Abs => self.borrow_case_subject(subject, span)?,
            crate::ast::CaseMode::Dat => self.consume_case_subject(subject, span)?,
        }
        let branch_state = self.snapshot_binding_states();
        let branch_count = branch_state.len();
        let branch_results = self.validate_case_branches(
            (mode, returning),
            subject,
            branches,
            &subject_type,
            &branch_state,
            branch_count,
            span,
        )?;
        if let Some(joined_state) = self.join_arms(&branch_results, Conditional::Case, span)? {
            let joined = Transition::new(
                OwnershipEventKind::Joined,
                OwnershipCause::BranchJoin(BranchConstruct::Case),
                end_of(span),
            );
            self.restore_binding_states(&joined_state, &joined);
        }
        self.leave_scope();
        self.refreeze_holder_borrows(span);
        Ok(())
    }

    /// REQ-TYPE-0054, BUG-0286: a `case` whose value is used, also one that ends an arm as its value,
    /// hands the value over in every arm that stays.
    #[allow(clippy::too_many_arguments)]
    fn validate_case_branches(
        &mut self,
        (mode, returning): (crate::ast::CaseMode, bool),
        subject: &Expr,
        branches: &[CaseBranch],
        subject_type: &str,
        branch_state: &[(OwnershipState, AccessState)],
        branch_count: usize,
        case_span: SourceSpan,
    ) -> Result<Vec<ArmEnd>, SemanticError> {
        let (mut branch_results, mut origin) = (Vec::new(), ConditionalOrigin::default());
        let initial_apart = self.ended_apart.clone();
        let mut value = ArmValue::default();
        let (mut seen, mut wildcard_seen) = (BTreeSet::new(), false);
        // A statement `case` discards the value of its arms.
        let value_used = !self.discarded_expression;
        // A `case` that is the tail of an arm whose value is used is that value (`mark_value_tail`).
        let value_tail = self.value_tail_spans.contains(&(case_span.start, case_span.end));
        let mut valueless_arm = false;
        let mut views = self.fork_held_views();
        for (arm, branch) in branches.iter().enumerate() {
            let arm_start = Transition::new(
                OwnershipEventKind::Restored,
                OwnershipCause::BranchStart(BranchConstruct::Case),
                start_of(branch.span),
            );
            self.restore_binding_states(branch_state, &arm_start);
            self.ended_apart.clone_from(&initial_apart);
            self.validate_branch_order(&mut seen, &mut wildcard_seen, branch)?;
            self.validate_pattern(&branch.pattern, subject_type, subject)?;
            self.enter_case_arm(branch, mode, subject)?;
            let leaves = self.visit_case_arm(branch, returning, value_tail)?;
            origin = origin.with(self.case_body_origin(&branch.body)?);
            let leaves = leaves || branch.body.always_leaves();
            self.end_held_views(&mut views, leaves, branch.span);
            self.merge_arm_type(&mut value, branch, case_span)?;
            self.note_arm_value(&mut value, &branch.body, case_span);
            valueless_arm |=
                !branch.body.always_leaves() && !case_branch_has_value(self, &branch.body);
            self.leave_scope();
            if !leaves {
                branch_results.push(self.arm_end(arm, branch_count));
            }
        }
        self.join_held_views(views);
        // A `case` that ends a valued arm is that value.
        if (value_used || value_tail) && valueless_arm {
            self.reject_valueless_arm(value.name.as_deref(), case_span)?;
        }
        self.record_conditional_origin(case_span, origin);
        let yielded = value.yielded(self.expected_expression_type.as_ref(), value_used);
        if let Some(type_name) = yielded {
            self.case_result_types.insert(self.expression_cache_key(case_span), type_name);
        }
        Ok(branch_results)
    }

    /// Notes the type of the value that the arm `body` yields in `value`. It is read while the
    /// scope of the arm is open: the last expression may name a binding of the arm.
    /// REQ-CLEAN-0048
    fn note_arm_value(&self, value: &mut ArmValue, body: &CaseBody, case_span: SourceSpan) {
        let Some((tail, _)) = case_body_tail(body) else { return };
        if value.written.is_none() {
            value.written = self.expression_type_name(tail).filter(|name| name != "Void");
            value.first = value.written.as_ref().and_then(|_| self.arm_value_type(tail, case_span));
        }
    }

    /// The type of `tail`, the value of an arm of the `case` at `case_span`, with the identity
    /// of what it names: the one that the analysis resolved, or the builtin type of a value
    /// that has no other, like the number that an intrinsic gives.
    /// REQ-CG-0049
    fn arm_value_type(&self, tail: &Expr, case_span: SourceSpan) -> Option<TypeName> {
        self.resolved_type_name(tail).or_else(|| self.builtin_type_name(tail, case_span))
    }

    /// Joins the type of the value of `branch` into the type of the `case` at `case_span`;
    /// an arm of another type is a type mismatch (E1025).
    fn merge_arm_type(
        &self,
        value: &mut ArmValue,
        branch: &CaseBranch,
        case_span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(candidate) = self
            .arm_literal_type(&branch.body)
            .or_else(|| super::analyzer::case_branch_type(self, &branch.body))
        else {
            return Ok(());
        };
        if let Some(expected) = value.name.as_ref()
            && expected != &candidate
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::TypeMismatch {
                    callee: "case".to_owned(),
                    parameter: "branches".to_owned(),
                    expected: expected.clone(),
                    found: candidate,
                },
                span: branch.span,
            });
        }
        value.name = Some(candidate);
        if value.agreed.is_none() {
            value.agreed = case_body_tail(&branch.body)
                .and_then(|(tail, _)| self.arm_value_type(tail, case_span));
        }
        Ok(())
    }

    /// The type of an arm whose value is an unsuffixed integer literal: the
    /// integer type that the `case` is declared to produce, the way the arm
    /// of an `if` takes it (ADR-0119, BUG-0150).
    fn arm_literal_type(&self, body: &CaseBody) -> Option<String> {
        let expected =
            super::analyzer::canonical_type_name(self.expected_expression_type.as_ref()?);
        let (tail, _) = case_body_tail(body)?;
        crate::semantic::calls::shapes::integer_literal_takes_type(&expected, tail)
            .then_some(expected)
    }

    /// REQ-TYPE-0054: rejects a `case` whose value is used while an arm yields none, the
    /// way an `if` does (E1025). `arm_type` is the type of the valued arms;
    /// without one the declared type of the position is the expected type.
    fn reject_valueless_arm(
        &self,
        arm_type: Option<&str>,
        case_span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let expected = arm_type.map(str::to_owned).or_else(|| {
            self.expected_expression_type.as_ref().map(super::analyzer::canonical_type_name)
        });
        let expected = expected.unwrap_or_else(|| "value".to_owned());
        Err(SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: "case".to_owned(),
                parameter: "branches".to_owned(),
                expected,
                found: "Void".to_owned(),
            },
            span: case_span,
        })
    }

    /// Opens the scope of one arm of a `case`, binds the variables of its
    /// pattern and checks its guard. The caller closes the scope.
    fn enter_case_arm(
        &mut self,
        branch: &CaseBranch,
        mode: crate::ast::CaseMode,
        subject: &Expr,
    ) -> Result<(), SemanticError> {
        self.enter_scope(branch.span);
        self.bind_pattern_variables(&branch.pattern, mode, subject)?;
        if mode == crate::ast::CaseMode::Dat {
            self.register_unbound_payload_cleanup(subject, &branch.pattern)?;
        }
        if let Some(guard) = &branch.guard {
            self.validate_case_guard(guard, branch.span)?;
        }
        Ok(())
    }

    fn validate_branch_order(
        &self,
        seen: &mut BTreeSet<String>,
        wildcard_seen: &mut bool,
        branch: &CaseBranch,
    ) -> Result<(), SemanticError> {
        let name = pattern_name(&branch.pattern);
        let guarded = branch.guard.is_some();
        if *wildcard_seen {
            return Err(unreachable_pattern(name, pattern_span(&branch.pattern)));
        }
        if is_wildcard(&branch.pattern) && !guarded {
            *wildcard_seen = true;
        } else if !guarded && !seen.insert(name.clone()) {
            return Err(duplicate_pattern(name, pattern_span(&branch.pattern)));
        }
        Ok(())
    }

    pub(in crate::semantic) fn snapshot_binding_states(
        &self,
    ) -> Vec<(OwnershipState, AccessState)> {
        self.model
            .bindings
            .iter()
            .map(|binding| (binding.ownership.clone(), binding.access.clone()))
            .collect()
    }

    pub(in crate::semantic) fn restore_binding_states(
        &mut self,
        snapshot: &[(OwnershipState, AccessState)],
        transition: &Transition,
    ) {
        for (index, (ownership, access)) in snapshot.iter().enumerate() {
            self.model.record_states(index, (ownership, access), transition);
        }
    }

    pub(in crate::semantic) fn snapshot_binding_prefix(
        &self,
        count: usize,
    ) -> Vec<(OwnershipState, AccessState)> {
        self.snapshot_binding_states().into_iter().take(count).collect()
    }

    /// Analyses the body of one arm inside its scope. The value of the arm
    /// leaves it when the `case` value is used (the `case` is no statement),
    /// so an owner named as that value is moved out before the arm's scope
    /// releases what it owns.
    ///
    /// When the `case` is the value of a `return` (`returning`), the arm
    /// leaves the verb where it ends: it gets an exit list of its own, under
    /// the span of the arm, unless the verb returns a value and the arm's
    /// value is itself a returned `case` or `if`, whose arms get theirs
    /// (ADR-0125). Returns whether the arm left the verb that way, so that it
    /// takes no part in the join.
    /// REQ-OWN-0017: the value of the arm is moved out before the arm releases its owners, also
    /// when the `case` is the value of an arm of another conditional (BUG-0287).
    /// REQ-OWN-0111: an `if` statement that ends an arm with a value is that value.
    fn visit_case_arm(
        &mut self,
        branch: &CaseBranch,
        returning: bool,
        value_tail: bool,
    ) -> Result<bool, SemanticError> {
        // A statement `case` discards the value of its arms.
        let value_used = !self.discarded_expression;
        let tail = case_body_tail(&branch.body);
        let nested = returning && {
            let tail_if = match &branch.body {
                CaseBody::Block(block) => match block.statements.last() {
                    Some(Stmt::If { span, .. }) => Some(*span),
                    _ => None,
                },
                CaseBody::Expression(_) => None,
            };
            self.returned_arms = tail_if.or_else(|| {
                tail.and_then(|(expression, _)| {
                    crate::semantic::ownership::returned_arms_span(expression)
                })
            });
            self.returned_arms.is_some()
        };
        // The tail of an arm of a `case` whose value is used is the value of the arm; the tail
        // of an arm of a statement `case` is a discard, and an arm written as an expression is
        // checked here, since no statement holds it.
        let value_arm = value_used || returning || value_tail;
        if value_arm && let Some((expression, _)) = tail {
            self.mark_value_tail(expression);
        }
        // An `if` statement that ends such an arm is its value too.
        if value_arm
            && let CaseBody::Block(block) = &branch.body
            && let Some(Stmt::If { span, .. }) = block.statements.last()
        {
            self.valued_if_tails.insert((span.start, span.end));
        }
        let discarded = self.discarded_expression;
        self.discarded_expression = discarded && !value_tail;
        let visited = self.visit_case_body(&branch.body);
        self.discarded_expression = discarded;
        visited?;
        if !value_arm && let CaseBody::Expression(expression) = &branch.body {
            self.reject_discarded_unhandled(expression)?;
            self.record_discarded_value(expression);
        }
        // The value leaves the arm whenever the arm has one, also when
        // the `case` is the value of an arm of another conditional.
        if value_arm && let Some((expression, span)) = tail {
            self.consume_value_tail(expression, span, OwnershipCause::BlockValue)?;
        }
        let leaves = returning && (nested || !branch.body.always_leaves());
        if leaves && !nested {
            self.plan_return_unwind(branch.span);
        }
        Ok(leaves)
    }

    fn visit_case_body(&mut self, body: &CaseBody) -> Result<(), SemanticError> {
        match body {
            CaseBody::Expression(expression) => {
                let expected = self.expected_expression_type.clone();
                self.drops_next_value = self.conditional_value_dropped;
                self.visit_expression_with_expected(expression, expected.as_ref())
            }
            CaseBody::Block(block) => self.visit_block(block),
        }
    }
}

/// The expression whose value an arm produces: an expression arm itself, or
/// the unterminated tail of a block arm.
fn case_body_tail(body: &CaseBody) -> Option<(&Expr, SourceSpan)> {
    match body {
        CaseBody::Expression(expression) => {
            Some((expression.as_ref(), crate::parser::expression_span(expression)))
        }
        CaseBody::Block(block) => match block.statements.last() {
            Some(Stmt::Expression { expression, span, .. }) => Some((expression, *span)),
            _ => None,
        },
    }
}

/// Whether an arm produces a value: an expression arm, or a block that ends
/// in an expression or `if` that has a type. The value of the arm may be
/// written with a trailing `;` (`Err(e);`, a nested `case`), which is why
/// the type of the tail decides, not the `;`.
fn case_branch_has_value(analyzer: &Analyzer, body: &CaseBody) -> bool {
    let CaseBody::Block(block) = body else { return true };
    match block.statements.last() {
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            if_yields_value(analyzer, then_branch, else_branch.as_ref())
        }
        Some(Stmt::Expression { expression, .. }) => {
            analyzer.expression_type_name(expression).is_some_and(|name| name != "Void")
        }
        _ => false,
    }
}

/// Whether an `if` at the end of an arm yields a value: it needs an `else`
/// and every branch, through `else if` chains, must yield one or leave.
fn if_yields_value(
    analyzer: &Analyzer,
    then_branch: &Block,
    else_branch: Option<&IfBranch>,
) -> bool {
    let block_yields = |block: &Block| match block.statements.last() {
        Some(Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. }) => true,
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            if_yields_value(analyzer, then_branch, else_branch.as_ref())
        }
        Some(Stmt::Expression { expression, .. }) => {
            analyzer.expression_type_name(expression).is_some_and(|name| name != "Void")
        }
        _ => false,
    };
    block_yields(then_branch)
        && match else_branch {
            Some(IfBranch::Block(block)) => block_yields(block),
            Some(IfBranch::ElseIf(expression)) => match expression.as_ref() {
                Expr::If { then_branch, else_branch, .. } => {
                    if_yields_value(analyzer, then_branch, else_branch.as_ref())
                }
                _ => false,
            },
            None => false,
        }
}

fn is_plain_case_type(type_name: &str) -> bool {
    matches!(type_name, "Int" | "Bool" | "String" | "Usize") || primitive_type(type_name).is_some()
}
