use crate::ast::{
    Block, CaseBody, CaseBranch, Expr, IfBranch, PrimitiveType, Role, Stmt, TypeName,
    lookup_builtin_type, primitive_type,
};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::errors::{ReturnFault, SemanticError, SemanticErrorKind};
use crate::semantic::history::{OwnershipCause, Transition};
use crate::semantic::state::OwnershipState;

impl Analyzer {
    /// Checks a `return` and plans the cleanup of the scopes that it leaves. REQ-OWN-0108: the
    /// `return` names the value that it hands to the caller. REQ-OWN-0107: a verb that returns
    /// nothing has no `return`. The parser reports one in a program that is written; a program
    /// that reaches the analysis another way gets the same `E1172` here, at the keyword, before
    /// the value is analysed.
    pub(crate) fn visit_return(
        &mut self,
        expression: &Expr,
        statement_span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !self.returns_value() {
            let keyword = statement_span.start + "return".len();
            return Err(SemanticError {
                kind: SemanticErrorKind::Return(ReturnFault::InVerbWithoutResult),
                span: SourceSpan::new(statement_span.start, keyword),
            });
        }
        self.returned_arms = returned_arms_span(unwrap_grouping(expression));
        self.returned_expression = Some(expression_span(unwrap_grouping(expression)));
        let validated = self.validate_return_expression(expression);
        self.returned_arms = None;
        self.returned_expression = None;
        let fresh_view_field = self.deferred_fresh_view_field.take();
        validated?;
        if let Some(error) = fresh_view_field {
            return Err(error);
        }
        self.take_returned_value(expression, statement_span)?;
        self.plan_return_unwind(statement_span);
        Ok(())
    }

    /// Takes the returned value out of the verb: an owned result leaves its binding or its
    /// place, and a view or a loan that would leave with it is rejected. An `abs` result only
    /// observes, so nothing is taken.
    fn take_returned_value(
        &mut self,
        expression: &Expr,
        statement_span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.current_return_access == Some(crate::ast::ReturnAccess::Abs) {
            return Ok(());
        }
        let returned_expression = unwrap_grouping(expression);
        self.reject_owned_view_return(returned_expression)?;
        let Expr::Identifier { name, span, .. } = returned_expression else {
            // A returned field path (`return batch.index;`) leaves with the
            // value, so its owner releases only the fields it still holds.
            if matches!(returned_expression, Expr::FieldAccess { .. }) {
                self.consume_value_tail(
                    returned_expression,
                    statement_span,
                    OwnershipCause::Return,
                )?;
            }
            if contains_returned_borrow(expression) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::BorrowedReturn { name: "temporary borrow".to_owned() },
                    span: expression_span(expression),
                });
            }
            return Ok(());
        };
        self.move_returned_binding(name, *span)
    }

    /// Rejects a view that an owned return would hand to the caller as an owner: a value read by
    /// value through a view (REQ-VIEW-0037), and an `abs` view (`raw_slice`, a verb's `abs`
    /// result, an `if` or `case` with a branch that yields one), which is rejected with the
    /// `E1018` of a returned `abs` binding (REQ-VIEW-0091, REQ-VIEW-0059, REQ-VIEW-0094,
    /// REQ-OWN-0055). A returned `ref` keeps its own `E1018` for a temporary borrow.
    /// REQ-VIEW-0056, BUG-0287: an `if` or `case` with an arm that yields an `ins` loan is
    /// rejected with the `E1082` of the returned loan.
    fn reject_owned_view_return(&self, returned: &Expr) -> Result<(), SemanticError> {
        let span = expression_span(returned);
        self.reject_move_out_of_view(returned, span)?;
        if matches!(returned, Expr::Borrow { .. }) {
            return Ok(());
        }
        self.reject_loan_of_an_arm(returned, span)?;
        match self.abs_view_result(returned) {
            Some(name) => {
                Err(SemanticError { kind: SemanticErrorKind::BorrowedReturn { name }, span })
            }
            None => Ok(()),
        }
    }

    /// REQ-COPY-0031: a returned `abs` binding of a scalar type is a value that is copied, not a
    /// view that escapes (BUG-0268).
    fn move_returned_binding(&mut self, name: &str, span: SourceSpan) -> Result<(), SemanticError> {
        let Some(index) = self.participant(name, span)? else { return Ok(()) };
        self.reject_ins_return(index, name, span)?;
        if self.model.bindings[index].role == Role::Abs && !self.binding_is_scalar(index) {
            return Err(SemanticError {
                kind: SemanticErrorKind::BorrowedReturn { name: name.to_owned() },
                span,
            });
        }
        if self.model.bindings[index].access.is_frozen() {
            return Err(SemanticError {
                kind: SemanticErrorKind::MoveFrozen {
                    name: name.to_owned(),
                    borrow_ids: self.blocking_borrow_ids(index),
                },
                span,
            });
        }
        if matches!(self.model.bindings[index].ownership, OwnershipState::Active)
            && !self.binding_is_scalar(index)
        {
            self.record_ownership(
                index,
                OwnershipState::Moved,
                Transition::moved(OwnershipCause::Return, span),
            );
        }
        Ok(())
    }

    /// REQ-VIEW-0056: an `ins` loan cannot be returned. REQ-COPY-0031: a scalar `ins` binding is
    /// a value, and returning it copies the word.
    fn reject_ins_return(
        &self,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.model.bindings[index].role != Role::Ins || self.binding_is_scalar(index) {
            return Ok(());
        }
        Err(SemanticError { kind: SemanticErrorKind::EscapingLoan { name: name.to_owned() }, span })
    }

    /// Analyses the expression of a `return` and checks it against the result that the verb
    /// declares (REQ-OWN-0106).
    fn validate_return_expression(&mut self, expression: &Expr) -> Result<(), SemanticError> {
        let expected = self.current_return_type_name.clone();
        self.visit_expression_with_expected(expression, expected.as_ref())?;
        if self.current_return_access == Some(crate::ast::ReturnAccess::Abs) {
            self.validate_abs_return(expression)?;
        }
        if let Some(expected) = &expected {
            self.validate_return_type(expected, expression)?;
        }
        self.reject_arena_escape(expression)?;
        if self.current_return_access != Some(crate::ast::ReturnAccess::Abs) {
            self.reject_escaping_views(expression)?;
        }
        Ok(())
    }

    /// Rejects a returned value that refers into an arena of this verb:
    /// derived values (E1077) and arenas the verb created (REQ-OWN-0001). The
    /// arena an `erg` or `dat` parameter owns is handed back whole
    /// (REQ-OWN-0002).
    /// REQ-VIEW-0073, REQ-VIEW-0077: a value placed in an arena of this verb or in an `ins` arena cannot be returned.
    fn reject_arena_escape(&self, expression: &Expr) -> Result<(), SemanticError> {
        self.reject_local_arena_return(expression, expression_span(expression))?;
        if self.arena_provenances(expression).is_empty() {
            return Ok(());
        }
        let name = match unwrap_grouping(expression) {
            Expr::Identifier { name, span, .. } => {
                // Returning the arena an `erg` or `dat` parameter owns hands
                // the arena itself to the caller; it is not a derived value.
                if self.binding(name, *span).is_ok_and(|index| self.is_arena_owner_parameter(index))
                {
                    return Ok(());
                }
                name.clone()
            }
            _ => "arena-derived value".to_owned(),
        };
        if name.is_empty() {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ArenaReferenceEscape { name },
            span: expression_span(expression),
        })
    }

    /// Checks the returned value against `expected`, the result that the verb declares.
    /// REQ-STD-0020: an `abs` return may observe the contents of a box.
    fn validate_return_type(
        &mut self,
        expected: &crate::ast::TypeName,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if self.current_return_access == Some(crate::ast::ReturnAccess::Abs)
            && self.views_boxed_contents(expected, expression)
        {
            return Ok(());
        }
        if expected.name == "Result" {
            return self.validate_result_return_type(expected, expression);
        }
        let expected_name = super::super::analyzer::canonical_type_name(expected);
        let found = self.expression_type_name(expression).unwrap_or_else(|| "unknown".to_owned());
        if return_value_matches(expected, &expected_name, &found, expression) {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ReturnTypeMismatch { expected: expected_name, found },
            span: expression_span(expression),
        })
    }

    /// Checks a returned value against a declared `Result`. The `?` of `return f()?;` takes the
    /// payload out of the `Result` that `f` hands over, and the `return` hands it to the caller as
    /// the payload of the declared one, so two numeric payloads have one type (REQ-OWN-0120).
    fn validate_result_return_type(
        &self,
        expected: &crate::ast::TypeName,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if matches!(expression, Expr::Try { .. })
            && let Some(payload) = expected.arguments.first()
        {
            return self.validate_returned_payload(payload, expression);
        }
        let valid = if let Expr::Case { branches, .. } = expression {
            branches.iter().all(|branch| self.case_branch_returns_result(branch, expected))
        } else {
            let found = self.expression_type_name(expression);
            found.as_deref() == Some(super::super::analyzer::canonical_type_name(expected).as_str())
                || found.as_deref() == Some("Result")
        };
        if valid {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ReturnTypeMismatch {
                expected: super::super::analyzer::canonical_type_name(expected),
                found: self
                    .expression_type_name(expression)
                    .unwrap_or_else(|| "unknown".to_owned()),
            },
            span: expression_span(expression),
        })
    }

    /// REQ-OWN-0120: the payload that `?` hands to a `return` has the numeric type of the payload
    /// that the signature declares.
    fn validate_returned_payload(
        &self,
        declared: &TypeName,
        returned: &Expr,
    ) -> Result<(), SemanticError> {
        let numeric = declared.name == "Int"
            || primitive_type(&declared.name).is_some_and(|kind| kind != PrimitiveType::Void);
        if self.value_has_type(declared, returned)
            || !numeric && lookup_builtin_type(&declared.name) == self.expression_type(returned)
        {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ReturnTypeMismatch {
                expected: super::super::analyzer::canonical_type_name(declared),
                found: self.expression_type_name(returned).unwrap_or_else(|| "unknown".to_owned()),
            },
            span: expression_span(returned),
        })
    }

    /// Whether a branch of a returned `case` gives the verb's `Result` type. A branch that is a
    /// block ending in `return` gives the case no value (ADR-0052): its `return` has checked its own
    /// value, under the bindings of the branch (BUG-0258).
    fn case_branch_returns_result(&self, branch: &CaseBranch, expected: &TypeName) -> bool {
        match &branch.body {
            CaseBody::Expression(expression) => self.has_type(expression, expected),
            CaseBody::Block(block) => self.block_returns_result(block, expected),
        }
    }

    /// REQ-TYPE-0055, REQ-TYPE-0068: an `if` statement that ends the block is its value, so each
    /// arm of it gives the `Result` or leaves.
    fn block_returns_result(&self, block: &Block, expected: &TypeName) -> bool {
        match block.statements.last() {
            Some(Stmt::Expression { expression, .. }) => self.has_type(expression, expected),
            Some(Stmt::Return { .. }) => true,
            Some(Stmt::If { then_branch, else_branch, .. }) => {
                self.if_returns_result(then_branch, else_branch.as_ref(), expected)
            }
            _ => false,
        }
    }

    fn if_returns_result(
        &self,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
        expected: &TypeName,
    ) -> bool {
        let gives =
            |block: &Block| block.always_leaves() || self.block_returns_result(block, expected);
        let otherwise = match else_branch {
            Some(IfBranch::Block(block)) => gives(block),
            Some(IfBranch::ElseIf(nested)) => match nested.as_ref() {
                Expr::If { then_branch, else_branch, .. } => {
                    self.if_returns_result(then_branch, else_branch.as_ref(), expected)
                }
                _ => false,
            },
            None => false,
        };
        gives(then_branch) && otherwise
    }

    fn has_type(&self, expression: &Expr, expected: &TypeName) -> bool {
        let expected = super::super::analyzer::canonical_type_name(expected);
        self.expression_type_name(expression).as_ref() == Some(&expected)
    }
}

/// Whether the value `expression` of the type `found` is what a verb that declares `expected` hands
/// over: a value of that type, or a literal that names no type and is settled by the result.
/// REQ-OWN-0120: a value of another numeric type is not, and neither is a literal whose suffix
/// names one.
fn return_value_matches(
    expected: &crate::ast::TypeName,
    expected_name: &str,
    found: &str,
    expression: &Expr,
) -> bool {
    strip_reference_role(expected_name) == strip_reference_role(found)
        || literal_takes_type(&expected.name, expression)
}

fn strip_reference_role(type_name: &str) -> &str {
    type_name
        .strip_prefix("abs ")
        .or_else(|| type_name.strip_prefix("ins "))
        .or_else(|| type_name.strip_prefix("erg "))
        .or_else(|| type_name.strip_prefix("dat "))
        .unwrap_or(type_name)
}

fn contains_returned_borrow(expression: &Expr) -> bool {
    match expression {
        Expr::Borrow { .. } => true,
        Expr::Grouping { expression, .. } | Expr::Unary { expression, .. } => {
            contains_returned_borrow(expression)
        }
        Expr::Try { expression, .. } => contains_returned_borrow(expression),
        Expr::Binary { left, right, .. } => {
            contains_returned_borrow(left) || contains_returned_borrow(right)
        }
        Expr::Call { .. }
        | Expr::DottedCall { .. }
        | Expr::Constructor { .. }
        | Expr::Identifier { .. }
        | Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::BufferLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => false,
        Expr::StructLit { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } => false,
        Expr::Case { .. } | Expr::If { .. } => false,
        Expr::Cast { .. } => false,
    }
}

fn unwrap_grouping(mut expression: &Expr) -> &Expr {
    while let Expr::Grouping { expression: inner, .. } = expression {
        expression = inner;
    }
    expression
}

fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. }
        | Expr::Grouping { span, .. }
        | Expr::Unary { span, .. }
        | Expr::Binary { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Try { span, .. }
        | Expr::Call { span, .. }
        | Expr::DottedCall { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Case { span, .. }
        | Expr::Cast { span, .. }
        | Expr::If { span, .. } => *span,
    }
}

/// The span of a returned `case` or `if` whose arms each leave the verb with a
/// `return` of their own: every `if`, and a `case` whose block arms all end
/// with a value or leave by `return`, `break` or `continue` (ADR-0125). A
/// `case` with an arm that ends with a plain statement runs as a statement
/// whose arms rejoin, so its arms are joined like any `case`.
impl Analyzer {
    /// Whether the verb being analysed returns a value, as its signature declares it
    /// (REQ-OWN-0106).
    pub(crate) fn returns_value(&self) -> bool {
        crate::ast::returns_value(self.current_return_type_name.as_ref())
    }
}

pub(crate) fn returned_arms_span(expression: &Expr) -> Option<SourceSpan> {
    match expression {
        Expr::If { span, .. } => Some(*span),
        Expr::Case { branches, span, .. } => branches
            .iter()
            .all(|branch| match &branch.body {
                crate::ast::CaseBody::Expression(_) => true,
                crate::ast::CaseBody::Block(block) => block.statements.last().is_some_and(|last| {
                    matches!(
                        last,
                        crate::ast::Stmt::Expression { .. }
                            | crate::ast::Stmt::If { .. }
                            | crate::ast::Stmt::Return { .. }
                            | crate::ast::Stmt::Break { .. }
                            | crate::ast::Stmt::Continue { .. }
                    )
                }),
            })
            .then_some(*span),
        _ => None,
    }
}
