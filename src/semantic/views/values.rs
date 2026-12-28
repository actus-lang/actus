//! The values that are `abs` views and never owners (ADR-0021, ADR-0146): the result of
//! `raw_slice`, the result of a verb or role method declared `-> abs`, and an `if` or `case`
//! value with a branch that yields a view. Whoever holds such a value only observes its
//! origin, so it is held in the role `abs` alone: an owner position rejects it, and an `abs`
//! binding of it keeps every origin frozen for as long as the binding lives.

use crate::ast::{
    BindingOrigin, Block, CaseBody, Expr, HeldType, Holding, IfBranch, NodeId, ReturnAccess, Role,
    Stmt, TypeName,
};
use crate::lexer::SourceSpan;

use super::reads::path_prefix;
use crate::semantic::HeldBox;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{
    BranchConstruct, FreshViewOwner, HeldBranchMismatch, PartObserver, SemanticError,
    SemanticErrorKind,
};
use crate::semantic::resolutions::LanguageAction;

impl Analyzer {
    /// REQ-VIEW-0091, REQ-VIEW-0059, REQ-VIEW-0094: the value of `expression` is an `abs` view,
    /// never an owner, when it is the result of `raw_slice(buffer: abs b, ..)`, the result of a
    /// verb or role method declared `-> abs`, or an `if` or `case` value with a branch that yields
    /// a view. Returns how a diagnostic names the view (`abs result of sub`, or the name of an
    /// `abs` binding that a branch yields) and `None` for any other value. Parentheses and `ref`
    /// are seen through.
    ///
    /// REQ-VIEW-0112: the payload that a `?` takes out of an `Option[abs T]` or a `Result[abs T, E]`
    /// is a view as well.
    pub(in crate::semantic) fn abs_view_result(&self, expression: &Expr) -> Option<String> {
        match expression {
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.abs_view_result(expression)
            }
            Expr::Try { expression: operand, .. } if self.is_observed(expression) => {
                Some(match operand.ungrouped() {
                    Expr::Call { callee, .. } => format!("abs payload of {callee}"),
                    _ => "abs payload".to_owned(),
                })
            }
            Expr::Call { callee, id, .. } if self.call_returns_abs_view(*id) => {
                Some(format!("abs result of {callee}"))
            }
            Expr::If { .. } | Expr::Case { .. } => {
                let mut arms = Vec::new();
                branch_arms(expression, None, &mut arms);
                arms.into_iter().find_map(|(value, _)| self.arm_value(value).view.clone())
            }
            _ => None,
        }
    }

    /// REQ-VIEW-0059, REQ-VIEW-0065: whether a call yields an `abs` view: the action
    /// `raw_slice`, or a verb or role method whose signature declares an `abs` return.
    fn call_returns_abs_view(&self, call: NodeId) -> bool {
        let signature = self.call_signature(call);
        signature.is_some_and(|signature| signature.return_access == Some(ReturnAccess::Abs))
    }

    /// REQ-VIEW-0094, REQ-OWN-0005, BUG-0217: how a diagnostic names a branch value that is a
    /// view, or `None`: a value that is a view by `abs_view_result`, or an `abs` binding of a type
    /// that is not a scalar, which is a value (ADR-0126). A `ref x` branch observes `x` and leaves
    /// it with its owner, so it is a view like `abs result of sub`, unless `x` is a scalar. GitHub issue #295:
    /// a `String` is a participant as a struct is, so an observer of it is no owner either.
    pub(super) fn branch_view_name(&self, value: &Expr) -> Option<String> {
        if let Some(name) = self.abs_view_result(value) {
            return Some(name);
        }
        if let Expr::Borrow { expression, .. } = value
            && matches!(
                borrowed_value(expression),
                Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. }
            )
            && self.is_participant_value(borrowed_value(expression))
        {
            return borrow_name(value);
        }
        let Expr::Identifier { name, span, .. } = value else { return None };
        let index = self.named_binding(name, *span)?;
        (self.model.bindings[index].role == Role::Abs && self.is_participant_value(value))
            .then(|| name.clone())
    }

    /// Whether `value` has a type that is not a scalar, so it is a participant and no value
    /// (ADR-0126).
    fn is_participant_value(&self, value: &Expr) -> bool {
        self.type_of(value).is_some_and(|held| !self.is_scalar_type(held))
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
        self.reject_loan_of_an_arm(expression, span)?;
        match self.abs_view_result(expression).or_else(|| borrow_name(expression)) {
            Some(name) => Err(SemanticError {
                kind: SemanticErrorKind::InvalidOwnerInitializer { name },
                span,
            }),
            None => Ok(()),
        }
    }

    /// The type of `value`, which the analysis has judged, for an action that only reads it. The view
    /// that a call or an arm lends stands for the participant that it observes, so the action has
    /// the participant; a view that an element or a field keeps is one by the type of its slot.
    /// REQ-CG-0085, REQ-TYPE-0081
    pub(in crate::semantic) fn lent_type(&self, value: &Expr) -> Option<HeldType> {
        let mut arms = Vec::new();
        branch_arms(value.ungrouped(), None, &mut arms);
        let lends = |arm: &Expr| matches!(arm, Expr::Call { .. }) || !self.is_observed(arm);
        let held = self.type_of(value)?;
        let lent = held.holding == Holding::Observed && arms.iter().any(|(arm, _)| lends(arm));
        Some(if lent { HeldType { holding: Holding::Owned, ..held } } else { held })
    }

    /// Rejects `value`, which the analysis has judged, as what an owning place of the type `slot`
    /// takes, when it is a view of a participant of that type.
    /// REQ-VIEW-0091, REQ-VIEW-0059, REQ-CG-0085
    pub(in crate::semantic) fn reject_view_in_slot(
        &self,
        slot: &TypeName,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let owns = slot.reference_role.is_none() && self.type_moves_on_store(slot);
        match owns && self.is_observed(value) && self.value_has_type(slot, value) {
            true => self.reject_view_as_owner(value, span),
            false => Ok(()),
        }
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
    /// rejected with the `E1061` of branches that disagree. A value that owns no resource is
    /// copied from such a view, so every path leaves the binding a value of its own.
    pub(in crate::semantic) fn record_held_value(
        &mut self,
        role: &Role,
        initializer: &Expr,
        binding_index: usize,
    ) -> Result<(), SemanticError> {
        if *role != Role::Abs {
            return Ok(());
        }
        let value = borrowed_value(initializer);
        let mut arms = Vec::new();
        branch_arms(value, None, &mut arms);
        let fresh = arms.iter().filter(|(arm, _)| self.makes_fresh_owner_for(value, arm)).count();
        if fresh == 0 {
            self.judge_observed_part(value, binding_index)?;
            self.reject_held_part(value)?;
            self.record_observing_binding(binding_index, value);
            return Ok(());
        }
        let held_type = self.binding_type_names.get(&binding_index);
        let conditional = matches!(value, Expr::If { .. } | Expr::Case { .. });
        let made_box = held_type.filter(|_| conditional).and_then(|ty| self.made_box(ty, &arms));
        let holds_resource =
            made_box.is_some() || held_type.is_none_or(|ty| self.type_holds_resource(ty));
        if holds_resource && fresh < arms.len() {
            let construct = match value {
                Expr::Case { .. } => BranchConstruct::Case,
                _ => BranchConstruct::If,
            };
            let name = self.written_name(binding_index);
            let kind =
                SemanticErrorKind::HeldBranchMismatch(HeldBranchMismatch { name, construct });
            return Err(SemanticError { kind, span: crate::parser::expression_span(value) });
        }
        self.judge_observed_part(value, binding_index)?;
        for (arm, _) in arms {
            if !self.makes_fresh_owner_for(value, arm) {
                self.record_copied_view(arm);
            } else if holds_resource {
                self.reject_held_part(borrowed_value(arm))?;
            }
        }
        if let Some(frame) = self.scopes.last_mut() {
            frame.held_values.push(binding_index);
        }
        if let Some(type_name) = made_box {
            let span = self.model.bindings[binding_index].span;
            self.record_observing(vec![span]);
            self.model.held_boxes.push(HeldBox { binding_index, span, type_name });
        }
        Ok(())
    }

    /// Records that the binding which is declared keeps a copy of what `view`, an arm of its
    /// value, observes.
    /// REQ-VIEW-0094, REQ-CG-0043
    fn record_copied_view(&mut self, view: &Expr) {
        let span = crate::parser::expression_span(borrowed_value(view));
        let start = self.model.verb_cleanups.last().map_or(0, |record| record.copied.start);
        if !self.model.copied_views[start..].contains(&span) {
            self.model.copied_views.push(span);
        }
    }

    /// REQ-CG-0043: the binding `binding_index` observes a place of another owner, so code
    /// generation gives it the place and no storage of its own, and neither to the conditionals
    /// in its `value`.
    fn record_observing_binding(&mut self, binding_index: usize, value: &Expr) {
        let mut observing = vec![self.model.bindings[binding_index].span];
        conditional_spans(value, &mut observing);
        self.record_observing(observing);
    }

    fn record_observing(&mut self, observing: Vec<SourceSpan>) {
        let start = self.model.verb_cleanups.last().map_or(0, |record| record.observing.start);
        for span in observing {
            if !self.model.observing_bindings[start..].contains(&span) {
                self.model.observing_bindings.push(span);
            }
        }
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
    /// REQ-OWN-0138: a value that a step holds, because a later part can leave, is judged as it is
    /// without that part.
    /// REQ-VIEW-0127: neither does it observe a part of a new value that ends with its statement.
    pub(in crate::semantic) fn reject_fresh_owner_in_view(
        &mut self,
        view_type: &TypeName,
        value: &Expr,
        holder: String,
    ) -> Result<(), SemanticError> {
        let mut owned_type = view_type.clone();
        owned_type.reference_role = None;
        let mut arms = Vec::new();
        let held = borrowed_value(value);
        branch_arms(held, None, &mut arms);
        let conditional = matches!(held, Expr::If { .. } | Expr::Case { .. });
        // A later part that can leave changes nothing about the value.
        let belongs_to_step = !conditional && self.is_in_step_of_fresh_value(held);
        let is_fresh = |arm: &Expr| belongs_to_step || self.makes_fresh_owner_for(held, arm);
        let fresh = arms.iter().find(|(arm, _)| is_fresh(arm)).copied();
        let owns = self.type_owns_released_resource(&owned_type)
            || conditional && self.made_box(&owned_type, &arms).is_some();
        let judged = match fresh.filter(|_| owns) {
            None => self.reject_unheld_part(held, PartObserver::Slot(holder)),
            Some((fresh, block)) => {
                let value_name = match belongs_to_step {
                    true => format!("`{}`", self.written_path(fresh)),
                    false => describe_fresh_arm(fresh, block),
                };
                let owner = FreshViewOwner { holder, value: value_name };
                let kind = SemanticErrorKind::FreshOwnerInViewField(owner);
                Err(SemanticError { kind, span: crate::parser::expression_span(value) })
            }
        };
        let Err(error) = judged else {
            self.record_viewed_arms(held, &arms);
            return Ok(());
        };
        if self.analyses_returned_value {
            self.deferred_fresh_view_field.get_or_insert(error);
            return Ok(());
        }
        Err(error)
    }

    /// Records how the value `value` of a field or a payload that observes it yields one of its
    /// `arms`: the place that the arm names, or, beside an arm that makes a value, a copy.
    /// REQ-CG-0043
    fn record_viewed_arms(&mut self, value: &Expr, arms: &[(&Expr, Option<&Block>)]) {
        if !matches!(value, Expr::If { .. } | Expr::Case { .. }) {
            return;
        }
        let (made, named): (Vec<&Expr>, Vec<&Expr>) =
            arms.iter().map(|(arm, _)| *arm).partition(|arm| self.arm_makes_fresh_owner(arm));
        if made.is_empty() {
            let mut observing = Vec::new();
            conditional_spans(value, &mut observing);
            return self.record_observing(observing);
        }
        named.into_iter().for_each(|arm| self.record_copied_view(arm));
    }

    /// Whether `arm`, which is `value` or the value of one of its arms, makes a fresh owner.
    /// REQ-VIEW-0098, REQ-CLEAN-0082
    fn makes_fresh_owner_for(&self, value: &Expr, arm: &Expr) -> bool {
        match value {
            Expr::If { .. } | Expr::Case { .. } => self.arm_makes_fresh_owner(arm),
            _ => self.yields_fresh_owner(arm),
        }
    }

    /// Whether `value` is a conditional with an arm that makes a fresh owner.
    /// REQ-VIEW-0098, REQ-OWN-0138
    pub(in crate::semantic) fn chooses_fresh_owner(&self, value: &Expr) -> bool {
        let chosen = borrowed_value(value);
        let mut arms = Vec::new();
        branch_arms(chosen, None, &mut arms);
        matches!(chosen, Expr::If { .. } | Expr::Case { .. })
            && arms.iter().any(|(arm, _)| self.arm_makes_fresh_owner(arm))
    }

    /// Whether `value` makes a fresh owner (`makes_fresh_owner`), or reads one out of a value
    /// that nothing holds (REQ-CLEAN-0090).
    pub(in crate::semantic) fn yields_fresh_owner(&self, value: &Expr) -> bool {
        !self.is_observed(value)
            && (self.makes_fresh_owner(value) || self.reads_fresh_value(borrowed_value(value)))
    }

    /// REQ-VIEW-0098, REQ-OWN-0098: whether `value` makes a fresh owner: a fresh owned value
    /// (ADR-0129), the value of a placement or the result of a role method declared to return an
    /// owned value. `ref` and parentheses are seen through. A `?` never reaches here: the statement is rewritten first,
    /// so its payload is a generated `erg` local that owns it (`nested_tries`).
    fn makes_fresh_owner(&self, value: &Expr) -> bool {
        match value {
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.makes_fresh_owner(expression)
            }
            // The arena tells where the value lies, not who owns it.
            Expr::Call { id, .. } if self.names_action(*id, LanguageAction::Place) => true,
            other => self.is_fresh_owned_value(other),
        }
    }
}

/// How `E1160` names the value of an arm that makes a fresh owner. The rewrite of a `?` that is
/// the value of an arm binds its payload to a generated owner that the arm declares (BUG-0217);
/// the message names the `?` that the program wrote, never the generated name.
fn describe_fresh_arm(value: &Expr, block: Option<&Block>) -> String {
    let Expr::Identifier { name, .. } = value else { return describe_fresh(value) };
    let tried = block.and_then(|block| {
        block.statements.iter().find_map(|statement| match statement {
            Stmt::OwnerDecl {
                origin: BindingOrigin::Analysis,
                name: declared,
                initializer: Expr::Try { expression, .. },
                ..
            } if declared == name => Some(expression),
            _ => None,
        })
    });
    match tried {
        Some(expression) => format!("the `?` payload of {}", describe_fresh(expression)),
        None => describe_fresh(value),
    }
}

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
        Expr::FieldAccess { .. } | Expr::Index { .. } => format!("`{}`", path_prefix(value)),
        _ => "this value".to_owned(),
    }
}

/// The value a `ref` initializer borrows, through parentheses.
pub(in crate::semantic) fn borrowed_value(expression: &Expr) -> &Expr {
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

/// Collects the values an expression yields, each with the block whose value it is, if any.
pub(in crate::semantic) fn branch_arms<'a>(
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

/// The spans of `value`, when it is a conditional, and of the conditionals that its arms yield.
fn conditional_spans(value: &Expr, spans: &mut Vec<SourceSpan>) {
    match value {
        Expr::Grouping { expression, .. } => conditional_spans(expression, spans),
        Expr::If { then_branch, else_branch, span, .. } => {
            spans.push(*span);
            if_spans(then_branch, else_branch.as_ref(), spans);
        }
        Expr::Case { branches, span, .. } => {
            spans.push(*span);
            for branch in branches {
                match &branch.body {
                    CaseBody::Expression(value) => conditional_spans(value, spans),
                    CaseBody::Block(block) => block_spans(block, spans),
                }
            }
        }
        _ => {}
    }
}

fn if_spans(then_branch: &Block, else_branch: Option<&IfBranch>, spans: &mut Vec<SourceSpan>) {
    block_spans(then_branch, spans);
    match else_branch {
        Some(IfBranch::Block(block)) => block_spans(block, spans),
        Some(IfBranch::ElseIf(nested)) => conditional_spans(nested, spans),
        None => {}
    }
}

fn block_spans(block: &Block, spans: &mut Vec<SourceSpan>) {
    match block.statements.last() {
        Some(Stmt::Expression { expression, .. }) => conditional_spans(expression, spans),
        Some(Stmt::If { then_branch, else_branch, span, .. }) => {
            spans.push(*span);
            if_spans(then_branch, else_branch.as_ref(), spans);
        }
        _ => {}
    }
}
