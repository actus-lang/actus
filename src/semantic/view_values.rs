//! The values that are `abs` views and never owners (ADR-0021, ADR-0146): the result of
//! `raw_slice`, the result of a verb or role method declared `-> abs`, and an `if` or `case`
//! value with a branch that yields a view. Whoever holds such a value only observes its
//! origin, so it is held in the role `abs` alone: an owner position rejects it, and an `abs`
//! binding of it keeps every origin frozen for as long as the binding lives.

use crate::ast::{Argument, Block, CaseBody, Expr, IfBranch, ReturnAccess, Role, Stmt};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{BranchConstruct, SemanticError, SemanticErrorKind};
use super::model::{Origin, OriginRoot};

impl Analyzer {
    /// REQ-VIEW-0091, REQ-VIEW-0059, REQ-VIEW-0094: the value of `expression` is an `abs` view,
    /// never an owner, when it is the result of `raw_slice(buffer: abs b, ..)`, the result of a
    /// verb or role method declared `-> abs`, or an `if` or `case` value with a branch that yields
    /// a view. Returns how a diagnostic names the view (`abs result of sub`, or the name of an
    /// `abs` binding that a branch yields) and `None` for any other value. Parentheses and `ref`
    /// are seen through.
    pub(in crate::semantic) fn abs_view_result(&self, expression: &Expr) -> Option<String> {
        match expression {
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.abs_view_result(expression)
            }
            Expr::Call { callee, arguments, span, .. }
                if self.call_returns_abs_view(callee, arguments, *span) =>
            {
                Some(format!("abs result of {callee}"))
            }
            Expr::If { .. } | Expr::Case { .. } => {
                self.branch_views(expression).into_iter().next().map(|(name, _)| name)
            }
            _ => None,
        }
    }

    /// REQ-VIEW-0059, REQ-VIEW-0065: whether a call yields an `abs` view: the intrinsic
    /// `raw_slice`, or a verb or role method whose signature declares an `abs` return.
    fn call_returns_abs_view(
        &self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> bool {
        if self.makes_raw_slice_view(callee) {
            return true;
        }
        if let Some(signature) = self.receiver_method_signature(callee, arguments, span) {
            return signature.return_access == Some(ReturnAccess::Abs);
        }
        self.call_signature_name(callee)
            .and_then(|name| self.signatures.get(&name))
            .is_some_and(|signature| signature.return_access == Some(ReturnAccess::Abs))
    }

    /// REQ-VIEW-0094: the branch values of an `if` or `case` that are views, each with the name a
    /// diagnostic gives it. A branch value is a view when it is one by `abs_view_result`, or when
    /// it names an `abs` binding of a type that is not a scalar: a scalar is a value (ADR-0126).
    fn branch_views<'a>(&self, expression: &'a Expr) -> Vec<(String, &'a Expr)> {
        let mut values = Vec::new();
        branch_values(expression, &mut values);
        values
            .into_iter()
            .filter_map(|value| self.branch_view_name(value).map(|name| (name, value)))
            .collect()
    }

    fn branch_view_name(&self, value: &Expr) -> Option<String> {
        if let Some(name) = self.abs_view_result(value) {
            return Some(name);
        }
        let Expr::Identifier { name, span } = value else { return None };
        let index = self.binding(name, *span).ok()?;
        (self.model.bindings[index].role == Role::Abs && self.is_move_only_aggregate(value))
            .then(|| name.clone())
    }

    /// REQ-VIEW-0091, REQ-VIEW-0059, REQ-OWN-0055, REQ-VIEW-0094: a view does not become an owner,
    /// so an `erg` binding, an assignment to an owner, an owning field and an owned payload reject
    /// it with the `E1019` of an owner initialized from a view. REQ-OWN-0005, REQ-VIEW-0002: a
    /// `ref` borrow is a view as well, so it never initializes an owner either.
    pub(in crate::semantic) fn reject_view_as_owner(
        &self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match self.abs_view_result(expression).or_else(|| borrow_name(expression)) {
            Some(name) => Err(SemanticError {
                kind: SemanticErrorKind::InvalidOwnerInitializer { name },
                span,
            }),
            None => Ok(()),
        }
    }

    /// REQ-VIEW-0094: an `abs` binding or an `abs` field that holds an `if` or `case` value
    /// observes every origin of the views its branches yield, so each of those owners stays
    /// frozen until the holder ends, whichever branch runs. Any other value freezes nothing here.
    pub(in crate::semantic) fn freeze_branch_view_origins(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let mut unwrapped = expression;
        while let Expr::Grouping { expression, .. } = unwrapped {
            unwrapped = expression;
        }
        if !matches!(unwrapped, Expr::If { .. } | Expr::Case { .. }) {
            return Ok(());
        }
        let mut owners = Vec::new();
        for (_, value) in self.branch_views(unwrapped) {
            for owner in owner_roots(self.origin_of(value)) {
                if !owners.contains(&owner) {
                    owners.push(owner);
                }
            }
        }
        for binding_index in owners {
            self.register_origin_borrow(&Origin::Binding { binding_index }, span)?;
        }
        Ok(())
    }
}

impl Analyzer {
    /// REQ-CLEAN-0082, BUG-0202: an `abs` binding of a fresh owner (`abs view = ref Buffer[1];`,
    /// `ref make()`, or an `if` or `case` whose every branch makes one) is the only participant
    /// that can reach that owner, so the owner is a temporary of the binding's scope and is
    /// released once where the scope ends.
    ///
    /// REQ-VIEW-0094, REQ-CLEAN-0024, BUG-0207: an `if` or `case` with a branch that makes a
    /// fresh owner and another that yields a view would leave the binding holding an owner on
    /// one path and nothing to release on the other, and only a hidden run-time flag could tell
    /// the paths apart at the scope end. The branches must leave the same state, so it is
    /// rejected with the `E1061` of branches that disagree.
    pub(in crate::semantic) fn record_held_value(
        &mut self,
        role: &Role,
        name: &str,
        initializer: &Expr,
        binding_index: usize,
    ) -> Result<(), SemanticError> {
        if *role != Role::Abs
            || !self
                .binding_type_names
                .get(&binding_index)
                .is_some_and(|type_name| self.type_holds_resource(type_name))
        {
            return Ok(());
        }
        let value = borrowed_value(initializer);
        let mut values = Vec::new();
        branch_values(value, &mut values);
        let fresh = values
            .iter()
            .filter(|value| {
                matches!(value, Expr::BufferLiteral { .. }) || self.is_fresh_owned_value(value)
            })
            .count();
        if fresh == 0 {
            return Ok(());
        }
        if fresh < values.len() {
            let construct = match value {
                Expr::Case { .. } => BranchConstruct::Case,
                _ => BranchConstruct::If,
            };
            let kind = SemanticErrorKind::HeldBranchMismatch { name: name.to_owned(), construct };
            return Err(SemanticError { kind, span: crate::parser::expression_span(value) });
        }
        if let Some(frame) = self.scopes.last_mut() {
            frame.held_values.push(binding_index);
        }
        Ok(())
    }
}

/// The value a `ref` initializer borrows, through parentheses.
fn borrowed_value(expression: &Expr) -> &Expr {
    match expression {
        Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
            borrowed_value(expression)
        }
        other => other,
    }
}

/// How `E1019` names a `ref` borrow written where an owner is expected, or `None` for any other
/// expression.
fn borrow_name(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Grouping { expression, .. } => borrow_name(expression),
        Expr::Borrow { expression, .. } => Some(match expression.as_ref() {
            Expr::Identifier { name, .. } => format!("ref {name}"),
            _ => "ref view".to_owned(),
        }),
        _ => None,
    }
}

/// The owners that an origin names.
fn owner_roots(origin: Origin) -> Vec<usize> {
    match origin {
        Origin::Binding { binding_index } => vec![binding_index],
        Origin::Multiple { roots } => roots
            .into_iter()
            .filter_map(|root| match root {
                OriginRoot::Binding(index) => Some(index),
                OriginRoot::Parameter(_) => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Collects the values an expression yields: every branch value of an `if` or `case`, nested
/// ones included, or the expression itself.
fn branch_values<'a>(expression: &'a Expr, values: &mut Vec<&'a Expr>) {
    match expression {
        Expr::Grouping { expression, .. } => branch_values(expression, values),
        Expr::If { then_branch, else_branch, .. } => {
            if_values(then_branch, else_branch.as_ref(), values);
        }
        Expr::Case { branches, .. } => {
            for branch in branches {
                match &branch.body {
                    CaseBody::Expression(expression) => branch_values(expression, values),
                    CaseBody::Block(block) => block_values(block, values),
                }
            }
        }
        other => values.push(other),
    }
}

fn if_values<'a>(
    then_branch: &'a Block,
    else_branch: Option<&'a IfBranch>,
    values: &mut Vec<&'a Expr>,
) {
    block_values(then_branch, values);
    match else_branch {
        Some(IfBranch::Block(block)) => block_values(block, values),
        Some(IfBranch::ElseIf(nested)) => branch_values(nested, values),
        None => {}
    }
}

/// The value of a block is its last statement when that is an expression or an `if`.
fn block_values<'a>(block: &'a Block, values: &mut Vec<&'a Expr>) {
    match block.statements.last() {
        Some(Stmt::Expression { expression, .. }) => branch_values(expression, values),
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            if_values(then_branch, else_branch.as_ref(), values);
        }
        _ => {}
    }
}
