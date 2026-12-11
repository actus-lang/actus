//! The values that are `abs` views and never owners (ADR-0021, ADR-0146): the result of
//! `raw_slice`, the result of a verb or role method declared `-> abs`, and an `if` or `case`
//! value with a branch that yields a view. Whoever holds such a value only observes its
//! origin, so it is held in the role `abs` alone: an owner position rejects it, and an `abs`
//! binding of it keeps every origin frozen for as long as the binding lives.

use crate::ast::{Argument, Block, CaseBody, Expr, IfBranch, ReturnAccess, Role, Stmt, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{BranchConstruct, FreshViewOwner, SemanticError, SemanticErrorKind};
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

    /// REQ-VIEW-0094, REQ-OWN-0005, BUG-0217: how a diagnostic names a branch value that is a
    /// view, or `None`. A `ref x` branch observes `x` and leaves it with its owner, so it is a view
    /// like `abs result of sub`, unless `x` is a scalar, which is a value (ADR-0126).
    fn branch_view_name(&self, value: &Expr) -> Option<String> {
        if let Some(name) = self.abs_view_result(value) {
            return Some(name);
        }
        if let Expr::Borrow { expression, .. } = value
            && matches!(
                borrowed_value(expression),
                Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. }
            )
            && self.is_move_only_aggregate(borrowed_value(expression))
        {
            return borrow_name(value);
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
    /// REQ-CLEAN-0082, BUG-0202, BUG-0216: an `abs` binding of a fresh owner (`abs view = ref
    /// Buffer[1];`, `ref make()`, the owned result of a role method, or an `if` or `case` whose
    /// every branch makes one, a branch that ends with an owner it declares included) is the only
    /// participant that can reach that owner, so the owner is a temporary of the binding's scope
    /// and is released once where the scope ends.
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
        let mut arms = Vec::new();
        branch_arms(value, None, &mut arms);
        let fresh = arms.iter().filter(|(value, block)| {
            self.arm_makes_fresh_owner(value, *block)
                || self.takes_from_temporary(borrowed_value(value))
        });
        let fresh = fresh.count();
        if fresh == 0 {
            return Ok(());
        }
        if fresh < arms.len() {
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

impl Analyzer {
    /// REQ-VIEW-0098, BUG-0215: an `abs` field of a struct literal, or an `abs` payload of an enum
    /// value, only observes a participant that another owner keeps. A value that makes a fresh
    /// owner there hands it to nobody: the holder observes it, no participant owns it, and the
    /// holder can be handed on, so no scope's exit list could release it (ADR-0125). Such a value
    /// is rejected with `E1160`, and so is an `if` or `case` with one branch that makes one. A
    /// value of a type that owns no resource has nothing to release and is unaffected. Inside the
    /// value of a `return` the error waits for the checks of the returned value, so a returned
    /// holder of a temporary keeps its `E1018`.
    pub(in crate::semantic) fn reject_fresh_owner_in_view(
        &mut self,
        view_type: &TypeName,
        value: &Expr,
        holder: String,
    ) -> Result<(), SemanticError> {
        let mut owned_type = view_type.clone();
        owned_type.reference_role = None;
        if !self.type_owns_released_resource(&owned_type) {
            return Ok(());
        }
        let mut arms = Vec::new();
        branch_arms(borrowed_value(value), None, &mut arms);
        let fresh =
            arms.into_iter().find(|(value, block)| self.arm_makes_fresh_owner(value, *block));
        let Some((fresh, block)) = fresh else { return Ok(()) };
        let owner = FreshViewOwner { holder, value: describe_fresh_arm(fresh, block) };
        let kind = SemanticErrorKind::FreshOwnerInViewField(owner);
        let error = SemanticError { kind, span: crate::parser::expression_span(value) };
        if self.returned_expression.is_some() {
            self.deferred_fresh_view_field.get_or_insert(error);
            return Ok(());
        }
        Err(error)
    }

    /// REQ-VIEW-0098, REQ-CLEAN-0082, BUG-0216: whether the value of one arm makes a fresh owner:
    /// the value makes one (`makes_fresh_owner`), or it names an `erg` or `dat` owner that the
    /// arm's `block` declares, which leaves the branch only as its value. An `abs` binding and an
    /// `abs` field judge their value by this one definition.
    fn arm_makes_fresh_owner(&self, value: &Expr, block: Option<&Block>) -> bool {
        self.makes_fresh_owner(value) || block.is_some_and(|block| owner_made_in(block, value))
    }

    /// REQ-VIEW-0098: whether `value` makes a fresh owner: a buffer literal, a fresh owned value
    /// (ADR-0129) or the result of a role method declared to return an owned value. `ref` and
    /// parentheses are seen through. A `?` never reaches here: the statement is rewritten first,
    /// so its payload is a generated `erg` local that owns it (`nested_tries`).
    fn makes_fresh_owner(&self, value: &Expr) -> bool {
        match value {
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.makes_fresh_owner(expression)
            }
            Expr::BufferLiteral { .. } => true,
            Expr::Call { callee, arguments, span, .. }
                if self.receiver_method_signature(callee, arguments, *span).is_some_and(
                    |signature| signature.return_access == Some(ReturnAccess::Owned),
                ) =>
            {
                true
            }
            other => self.is_fresh_owned_value(other),
        }
    }
}

/// REQ-VIEW-0098: whether `value`, the value of `block`, names an `erg` or `dat` owner that the
/// block itself declares: the owner is made in the branch and leaves it only as its value, like a
/// fresh owner.
fn owner_made_in(block: &Block, value: &Expr) -> bool {
    let Expr::Identifier { name, .. } = value else { return false };
    block.statements.iter().any(|statement| {
        matches!(statement, Stmt::OwnerDecl { role: Role::Erg | Role::Dat, name: declared, .. }
            if declared == name)
    })
}

/// How `E1160` names the value of an arm that makes a fresh owner. The rewrite of a `?` that is
/// the value of an arm binds its payload to a generated owner that the arm declares (BUG-0217);
/// the message names the `?` that the program wrote, never the generated name.
fn describe_fresh_arm(value: &Expr, block: Option<&Block>) -> String {
    let Expr::Identifier { name, .. } = value else { return describe_fresh(value) };
    let tried = block.and_then(|block| {
        block.statements.iter().find_map(|statement| match statement {
            Stmt::OwnerDecl {
                name: declared, initializer: Expr::Try { expression, .. }, ..
            } if declared == name && name.starts_with(GENERATED_PREFIX) => Some(expression),
            _ => None,
        })
    });
    match tried {
        Some(expression) => format!("the `?` payload of {}", describe_fresh(expression)),
        None => describe_fresh(value),
    }
}

/// The prefix of the name of a local that the rewrite of a nested `?` generates.
const GENERATED_PREFIX: &str = "__actus_generated_";

/// How `E1160` names the value that makes a fresh owner.
fn describe_fresh(value: &Expr) -> String {
    match value {
        Expr::Identifier { name, .. } => format!("the owner `{name}` made in a branch"),
        Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
            describe_fresh(expression)
        }
        Expr::BufferLiteral { .. } => "the buffer literal".to_owned(),
        Expr::StructLit { name, .. } => format!("the `{name}` literal"),
        Expr::Constructor { variant, .. } => format!("the constructor `{variant}`"),
        Expr::Call { callee, .. } => format!("the call to `{callee}`"),
        _ => "this value".to_owned(),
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
    let mut arms = Vec::new();
    branch_arms(expression, None, &mut arms);
    values.extend(arms.into_iter().map(|(value, _)| value));
}

/// Collects the values an expression yields, each with the block whose value it is, if any.
pub(super) fn branch_arms<'a>(
    expression: &'a Expr,
    block: Option<&'a Block>,
    arms: &mut Vec<(&'a Expr, Option<&'a Block>)>,
) {
    match expression {
        Expr::Grouping { expression, .. } => branch_arms(expression, block, arms),
        Expr::If { then_branch, else_branch, .. } => {
            if_arms(then_branch, else_branch.as_ref(), arms);
        }
        Expr::Case { branches, .. } => {
            for branch in branches {
                match &branch.body {
                    CaseBody::Expression(expression) => branch_arms(expression, None, arms),
                    CaseBody::Block(block) => block_arms(block, arms),
                }
            }
        }
        other => arms.push((other, block)),
    }
}

fn if_arms<'a>(
    then_branch: &'a Block,
    else_branch: Option<&'a IfBranch>,
    arms: &mut Vec<(&'a Expr, Option<&'a Block>)>,
) {
    block_arms(then_branch, arms);
    match else_branch {
        Some(IfBranch::Block(block)) => block_arms(block, arms),
        Some(IfBranch::ElseIf(nested)) => branch_arms(nested, None, arms),
        None => {}
    }
}

/// The value of a block is its last statement when that is an expression or an `if`.
fn block_arms<'a>(block: &'a Block, arms: &mut Vec<(&'a Expr, Option<&'a Block>)>) {
    match block.statements.last() {
        Some(Stmt::Expression { expression, .. }) => branch_arms(expression, Some(block), arms),
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            if_arms(then_branch, else_branch.as_ref(), arms);
        }
        _ => {}
    }
}
