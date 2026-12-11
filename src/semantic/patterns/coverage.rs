use crate::semantic::OwnershipCause;
use std::collections::HashSet;

use crate::ast::{Block, CaseBody, CaseBranch, Expr, IfBranch, Stmt, primitive_type};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::diagnostics::{
    duplicate_pattern, is_wildcard, pattern_name, pattern_span, unreachable_pattern,
};
use super::errors::{BranchConstruct, SemanticError, SemanticErrorKind, describe_branch_state};
use super::state::{AccessState, OwnershipState};
use crate::semantic::history::{OwnershipEventKind, Transition, end_of, start_of};

/// What the arms of a `case` yield.
#[derive(Default)]
struct ArmValue {
    /// The type that the arms agree on.
    name: Option<String>,
    /// The type of the first value, also when the arm writes a `;` after it.
    written: Option<String>,
    /// The first type that the analysis of an arm resolved.
    resolved: Option<crate::ast::TypeName>,
}

impl Analyzer {
    /// `case abs` freezes its subject for the case scope (REQ-VIEW-0005, REQ-VIEW-0007), `case dat`
    /// consumes it first (REQ-OWN-0008), every arm starts from the same snapshot (REQ-OWN-0007,
    /// REQ-OWN-0010) and the arms are joined by `validate_branch_join`.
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
        self.validate_branch_join(&branch_results, BranchConstruct::Case, span)?;
        if let Some(joined_state) = branch_results.first() {
            let joined = Transition::new(
                OwnershipEventKind::Joined,
                OwnershipCause::BranchJoin(BranchConstruct::Case),
                end_of(span),
            );
            self.restore_binding_states(joined_state, &joined);
        }
        self.leave_scope();
        self.refreeze_holder_borrows(span);
        Ok(())
    }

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
    ) -> Result<Vec<Vec<(OwnershipState, AccessState)>>, SemanticError> {
        let (mut branch_results, mut arm_views) = (Vec::new(), Vec::new());
        let mut value = ArmValue::default();
        let (mut seen, mut wildcard_seen) = (HashSet::new(), false);
        // A statement `case` discards the value of its arms, and so does the
        // `return case` of a verb that returns nothing.
        let returned_nothing = !self.returns_value() && self.returned_expression == Some(case_span);
        let value_used = !self.discarded_expression && !returned_nothing;
        // A `case` that is the tail of an arm whose value is used is that value (`mark_value_tail`).
        let value_tail = self.value_tail_spans.contains(&(case_span.start, case_span.end));
        let mut valueless_arm = false;
        for branch in branches {
            let arm_start = Transition::new(
                OwnershipEventKind::Restored,
                OwnershipCause::BranchStart(BranchConstruct::Case),
                start_of(branch.span),
            );
            self.restore_binding_states(branch_state, &arm_start);
            self.validate_branch_order(&mut seen, &mut wildcard_seen, branch)?;
            self.validate_pattern(&branch.pattern, subject_type, subject)?;
            let watermark = self.next_borrow_id;
            self.enter_case_arm(branch, mode, subject)?;
            let leaves = self.visit_case_arm(branch, returning, value_tail)?;
            arm_views.extend(self.case_body_view_origins(&branch.body));
            if leaves || case_branch_diverges(&branch.body) {
                self.end_leaving_holder_borrows(watermark, branch.span);
            }
            self.merge_arm_type(&mut value.name, branch)?;
            self.note_arm_value(&mut value, &branch.body);
            valueless_arm |=
                !case_branch_diverges(&branch.body) && !case_branch_has_value(self, &branch.body);
            self.leave_scope();
            if !leaves && !case_branch_diverges(&branch.body) {
                branch_results.push(self.snapshot_binding_prefix(branch_count));
            }
        }
        if value_used && valueless_arm {
            self.reject_valueless_arm(value.name.as_deref(), case_span)?;
        }
        self.record_conditional_views(case_span, arm_views);
        if let Some(name) = value.name.or(value.written.filter(|_| value_used)) {
            let spelled = super::calls::parse_type_name_key(&name, case_span);
            self.record_case_type(&name, value.resolved, spelled, case_span);
        }
        Ok(branch_results)
    }

    /// Records the type of the value of the `case` at `span`, which is called `name`: the type
    /// that the analysis of an arm found, or the one that the name spells.
    /// REQ-CLEAN-0048
    fn record_case_type(
        &mut self,
        name: &str,
        found: Option<crate::ast::TypeName>,
        spelled: Option<crate::ast::TypeName>,
        span: SourceSpan,
    ) {
        let found = found.filter(|found| super::analyzer::canonical_type_name(found) == name);
        if let Some(type_name) = found.or(spelled) {
            self.case_result_types.insert(self.expression_cache_key(span), type_name);
        }
    }

    /// Notes the type of the value that the arm `body` yields in `value`. It is read while the
    /// scope of the arm is open: the last expression may name a binding of the arm.
    /// REQ-CLEAN-0048
    fn note_arm_value(&self, value: &mut ArmValue, body: &CaseBody) {
        let Some((tail, _)) = case_body_tail(body) else { return };
        if value.resolved.is_none() {
            value.resolved = self.resolved_type_name(tail);
        }
        if value.written.is_none() {
            value.written = self.expression_type_name(tail).filter(|name| name != "Void");
        }
    }

    /// Joins the type of the value of `branch` into the type of the `case`;
    /// an arm of another type is a type mismatch (E1025).
    fn merge_arm_type(
        &self,
        result_type: &mut Option<String>,
        branch: &CaseBranch,
    ) -> Result<(), SemanticError> {
        let Some(candidate) = self
            .arm_literal_type(&branch.body)
            .or_else(|| super::analyzer::case_branch_type(self, &branch.body))
            .map(|candidate| self.normalize_imported_type_key(&candidate))
        else {
            return Ok(());
        };
        if let Some(expected) = result_type.as_ref()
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
        *result_type = Some(candidate);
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

    /// Rejects a `case` whose value is used while an arm yields none, the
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
        seen: &mut HashSet<String>,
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

    /// REQ-OWN-0010, REQ-OWN-0013: the branches of an `if` or a `case` must leave every binding in
    /// the same state (E1061).
    pub(in crate::semantic) fn validate_branch_join(
        &self,
        branch_results: &[Vec<(OwnershipState, AccessState)>],
        construct: BranchConstruct,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(expected_states) = branch_results.first() else { return Ok(()) };
        for states in branch_results.iter().skip(1) {
            for (index, (expected, found)) in expected_states.iter().zip(states).enumerate() {
                if expected.0 != found.0 || !self.same_branch_access(&expected.1, &found.1) {
                    let name = self.model.bindings[index].name.clone();
                    return Err(SemanticError {
                        kind: SemanticErrorKind::BranchStateMismatch {
                            name,
                            construct,
                            expected: describe_branch_state(&expected.0, &expected.1),
                            found: describe_branch_state(&found.0, &found.1),
                        },
                        span,
                    });
                }
            }
        }
        Ok(())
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
    /// REQ-OWN-0017: the value of the arm is moved out before the arm releases its owners.
    fn visit_case_arm(
        &mut self,
        branch: &CaseBranch,
        returning: bool,
        value_tail: bool,
    ) -> Result<bool, SemanticError> {
        // A statement `case` discards the value of its arms.
        let value_used = !self.discarded_expression;
        let tail = case_body_tail(&branch.body);
        let nested = returning && self.returns_value() && {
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
        let discarded = self.discarded_expression;
        self.discarded_expression = discarded && !value_tail;
        let visited = self.visit_case_body(&branch.body);
        self.discarded_expression = discarded;
        visited?;
        if !value_arm && let CaseBody::Expression(expression) = &branch.body {
            self.reject_discarded_unhandled(expression)?;
        }
        if (value_used || returning)
            && let Some((expression, span)) = tail
        {
            self.consume_value_tail(expression, span, OwnershipCause::BlockValue)?;
        }
        let leaves = returning && (nested || !case_branch_diverges(&branch.body));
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
            Some(Stmt::Expression { expression, span }) => Some((expression, *span)),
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

fn case_branch_diverges(body: &CaseBody) -> bool {
    let CaseBody::Block(block) = body else { return false };
    block.statements.last().is_some_and(|statement| {
        matches!(statement, Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. })
    })
}

fn is_plain_case_type(type_name: &str) -> bool {
    matches!(type_name, "Int" | "Bool" | "String" | "Usize") || primitive_type(type_name).is_some()
}
