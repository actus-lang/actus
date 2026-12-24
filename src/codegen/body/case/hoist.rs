//! Makes the conditional values of a statement steps of their own
//! (ADR-0133, REQ-CG-0009 to REQ-CG-0011, REQ-CG-0038, REQ-CG-0039).
//!
//! An `if` or a `case` is lowered with branches where it is the whole value of
//! a statement (`return`, `erg x = ..`, `x = case ..`). Where it stands inside
//! another expression, as an argument, an operand, a field, an index or a
//! condition, this pass binds it before the statement, so that the taken
//! branch is the only one that acts and the statements of that branch run
//! once. Three rules keep the meaning of the statement:
//!
//! - Evaluation order. Every part that is written before such a step is
//!   settled before it (`ast::evaluation_order`, `settle`).
//! - Short circuit. `left && right` is `if left { right } else { false }`, and
//!   `left || right` is `if left { true } else { right }`, wherever they stand,
//!   unless evaluating `right` on both paths changes nothing.
//! - A conditional that a select may compute (`select_safe`) stays in place.
//!
//! The branches of a conditional that a binding or an assignment receives are
//! blocks of their own (REQ-CG-0009): this pass hoists inside them in turn, so
//! that a conditional value inside a branch is bound in that branch and runs
//! only when the branch is taken.

use super::super::BackendExpressionProvider;
use super::hoist_shapes::{expression_span, lends_named_part, needs_step};
use super::nested::{normalize_case_branches, normalize_value_block, normalize_value_if_branch};
use crate::ast::{Argument, BindingOrigin, Expr, NodeIds, Place, Role, Stmt};
use crate::codegen::select_safe::selects_safely;
use crate::lexer::SourceSpan;

/// How a part of an expression takes part in it.
#[derive(Clone, Copy, Eq, PartialEq)]
enum PartUse {
    /// Its value is read where it is written.
    Value,
    /// It names a participant: a place that takes part when the action acts,
    /// after every part of the statement was evaluated.
    Participant,
}

/// Hoists the conditional values of one statement.
pub(super) struct Hoister<'a, P> {
    provider: &'a P,
    /// REQ-CG-0048: the identities that follow those of the verb being
    /// lowered, which the nodes that the hoisting adds take theirs from.
    pub(super) ids: &'a mut NodeIds,
    /// The bindings to declare before the statement, in evaluation order.
    pub(super) owners: Vec<Stmt>,
    /// The conditional that is the whole value of the statement is received
    /// by a binding or an assignment, so its branches are value branches that
    /// this pass hoists inside. A returned conditional lowers its branches as
    /// statements of their own, which hoist by themselves.
    value_root: bool,
}

impl<'a, P: BackendExpressionProvider> Hoister<'a, P> {
    pub(super) fn new(provider: &'a P, ids: &'a mut NodeIds) -> Self {
        Self { provider, ids, owners: Vec::new(), value_root: false }
    }

    /// A hoister for a statement that binds or assigns the value of a
    /// conditional.
    pub(super) fn for_value(provider: &'a P, ids: &'a mut NodeIds) -> Self {
        Self { provider, ids, owners: Vec::new(), value_root: true }
    }

    /// `expression` with every conditional value inside it bound first.
    pub(super) fn expression(&mut self, expression: &Expr) -> Expr {
        let mut rewritten = expression.clone();
        self.rewrite(&mut rewritten, false);
        rewritten
    }

    /// [`Hoister::expression`] for the whole value of a statement: a
    /// conditional stays there, and its own parts are hoisted.
    pub(super) fn whole_value(&mut self, expression: &Expr) -> Expr {
        let mut rewritten = expression.clone();
        self.rewrite(&mut rewritten, true);
        rewritten
    }

    /// Makes an `&&` or an `||` the `if` that evaluates the right operand only when the left one
    /// does not decide, unless it is not the `root` of its statement and evaluating the right
    /// operand on both paths changes nothing. Any other expression stays as it is.
    /// REQ-CG-0048: the operator keeps its identity as the `if`, and its operands keep theirs.
    /// REQ-CG-0009
    pub(super) fn branch_on_operator(&mut self, expression: &mut Expr, root: bool) {
        if let Expr::Binary { left, operator, right, span, id } = expression
            && operator.is_logical()
            && (root || !right.is_harmless_value())
        {
            let operation = (left.take(), *operator, right.take());
            *expression = Expr::short_circuit(operation, (*span, *id), self.ids);
        }
    }

    fn rewrite(&mut self, expression: &mut Expr, root: bool) {
        self.branch_on_operator(expression, root);
        if matches!(expression, Expr::If { .. } | Expr::Case { .. }) {
            self.conditional_value(expression, root);
            return;
        }
        let uses = self.part_uses(expression);
        self.in_order(expression.evaluated_parts_mut(), &uses);
    }

    /// How each part of `expression` takes part in it. An argument is a value
    /// unless its parameter takes a participant, a field or a payload is one
    /// unless it observes; the place an index names is read once the index is
    /// known.
    fn part_uses(&self, expression: &Expr) -> Vec<PartUse> {
        match expression {
            Expr::Call { callee, arguments, .. } => arguments
                .iter()
                .enumerate()
                .map(|(index, argument)| self.argument_use(callee, index, argument))
                .collect(),
            Expr::Index { .. } => vec![PartUse::Participant, PartUse::Value],
            Expr::StructLit { .. } | Expr::Constructor { .. } => {
                let observed = self.provider.observed_parts(expression).into_iter();
                observed
                    .map(|observed| if observed { PartUse::Participant } else { PartUse::Value })
                    .collect()
            }
            _ => vec![PartUse::Value; expression.evaluated_parts().len()],
        }
    }

    fn argument_use(&self, callee: &str, index: usize, argument: &Argument) -> PartUse {
        let participant = match argument.role {
            None => false,
            Some(Role::Ins) => true,
            Some(Role::Abs | Role::Erg | Role::Dat) => {
                !self.provider.parameter_is_scalar(callee, index, argument)
            }
        };
        if participant { PartUse::Participant } else { PartUse::Value }
    }

    /// The parts of one evaluation, in source order. The last one that is a
    /// step of its own, because it holds a conditional value or because it
    /// lends what an earlier part names, runs before the statement, so the
    /// parts before it are settled first.
    /// REQ-CG-0038, REQ-CG-0039
    fn in_order(&mut self, parts: Vec<&mut Expr>, uses: &[PartUse]) {
        let changes = parts.iter().map(|part| part.changed_bindings()).collect::<Vec<_>>();
        let lends = |index: usize| {
            (0..index).any(|earlier| {
                uses[earlier] == PartUse::Participant
                    && parts[earlier].place_root().is_some_and(|root| changes[index].contains(root))
            })
        };
        let lending = (0..parts.len()).map(lends).collect::<Vec<_>>();
        let Some(last) =
            (0..parts.len()).rposition(|index| lending[index] || needs_step(parts[index]))
        else {
            return;
        };
        for (index, part) in parts.into_iter().enumerate().take(last + 1) {
            self.rewrite(part, false);
            if index < last {
                self.settle(part, uses[index]);
            } else if lending[index] {
                self.bind(part);
            }
        }
    }

    /// Settles `part`, which is written before a step: its value is held, whatever the step does,
    /// because a value is read where it is written, and so is an owner that a field or a payload
    /// takes over there. The place of a participant stays, with its indexes settled: it takes
    /// part when the action acts. A struct literal and a constructor do nothing themselves, so
    /// they are built where they stand, from settled parts.
    /// REQ-CG-0038, REQ-CG-0039
    fn settle(&mut self, part: &mut Expr, part_use: PartUse) {
        if part.is_compile_time_constant() {
            return;
        }
        match part {
            Expr::Grouping { expression, .. } => self.settle(expression, part_use),
            Expr::Borrow { expression, .. } => self.settle(expression, PartUse::Participant),
            Expr::StructLit { .. } | Expr::Constructor { .. } => {
                let uses = self.part_uses(part);
                for (part, part_use) in part.evaluated_parts_mut().into_iter().zip(uses) {
                    self.settle(part, part_use);
                }
            }
            _ if part_use == PartUse::Participant && part.place_root().is_some() => {
                self.settle_indexes(part)
            }
            _ if self.reads_step(part) => {}
            _ => self.bind(part),
        }
    }

    /// Settles the indexes of `place`, which names a participant.
    fn settle_indexes(&mut self, place: &mut Expr) {
        match place {
            Expr::Index { target, index, .. } => {
                self.settle_indexes(target);
                self.settle(index, PartUse::Value);
            }
            Expr::Grouping { expression: object, .. } | Expr::FieldAccess { object, .. } => {
                self.settle_indexes(object)
            }
            _ => {}
        }
    }

    /// Whether `part` is the read of a step of this statement, which nothing changes.
    fn reads_step(&self, part: &Expr) -> bool {
        let Expr::Identifier { name: read, .. } = part else { return false };
        self.owners.iter().any(|step| matches!(step, Stmt::OwnerDecl { name, .. } if name == read))
    }

    /// Expressions evaluated one after the other, such as the bounds of a
    /// loop: hoisting a later one settles the earlier ones first.
    pub(super) fn sequence(&mut self, expressions: &[&Expr]) -> Vec<Expr> {
        let mut rewritten = expressions.iter().map(|part| (*part).clone()).collect::<Vec<_>>();
        let uses = vec![PartUse::Value; rewritten.len()];
        self.in_order(rewritten.iter_mut().collect(), &uses);
        rewritten
    }

    /// The value that an assignment at `span` takes: a `case` or a `?`, which
    /// is lowered with branches, is bound first.
    /// REQ-CLEAN-0088, BUG-0272: the assignment takes the value from a generated owner, so what
    /// it assigns holds the new value in what follows.
    pub(super) fn received(&mut self, mut value: Expr, span: SourceSpan) -> Expr {
        if matches!(value, Expr::Case { .. } | Expr::Try { .. }) {
            let name = self.step_name(span);
            let read = Expr::Identifier { name: name.clone(), span, id: self.ids.fresh() };
            let initializer = std::mem::replace(&mut value, read);
            self.declare(name, initializer, span);
        }
        value
    }

    /// The name of the next binding, which holds a value made at `span`. No program can write it.
    fn step_name(&self, span: SourceSpan) -> String {
        format!("step {}..{} {}", span.start, span.end, self.owners.len())
    }

    /// Binds `value` to a new temporary and leaves the read of it.
    /// REQ-CG-0048: the value keeps its identity as the initializer of the
    /// temporary; the read and the declaration are new nodes.
    fn bind(&mut self, value: &mut Expr) {
        let span = expression_span(value);
        let name = self.step_name(span);
        let read = Expr::Identifier { name: name.clone(), span, id: self.ids.fresh() };
        let initializer = std::mem::replace(value, read);
        self.declare(name, initializer, span);
    }

    fn declare(&mut self, name: String, initializer: Expr, span: SourceSpan) {
        self.owners.push(Stmt::OwnerDecl {
            origin: BindingOrigin::Lowering,
            role: Role::Erg,
            name,
            ty: None,
            resolved_type: None,
            initializer,
            span,
            id: self.ids.fresh(),
        });
    }

    /// A conditional: a `root` one stays, any other is bound first unless a
    /// select may compute it.
    fn conditional_value(&mut self, expression: &mut Expr, root: bool) {
        if !root && selects_safely(expression) {
            if let Expr::If { condition, .. } = expression {
                self.rewrite(condition, false);
            }
            return;
        }
        self.conditional_parts(expression, !root || self.value_root);
        if !root {
            self.bind(expression);
        }
    }

    /// The tail of a value branch: a conditional that is the whole tail is
    /// bound even when a select may compute it, so that its merge is typed.
    pub(super) fn tail(&mut self, expression: &Expr) -> Expr {
        let mut tail = expression.clone();
        if matches!(tail, Expr::If { .. } | Expr::Case { .. }) {
            self.conditional_parts(&mut tail, true);
            self.bind(&mut tail);
        } else {
            self.rewrite(&mut tail, false);
        }
        tail
    }

    /// The conditional with its condition (or subject) hoisted. Its branches
    /// are hoisted inside when `value_branches` holds, as the value branches
    /// of a conditional that is bound.
    fn conditional_parts(&mut self, expression: &mut Expr, value_branches: bool) {
        match expression {
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.rewrite(condition, false);
                if value_branches {
                    *then_branch = normalize_value_block(self.provider, then_branch, self.ids);
                    *else_branch = else_branch
                        .as_ref()
                        .map(|branch| normalize_value_if_branch(self.provider, branch, self.ids));
                }
            }
            Expr::Case { subject, branches, .. } => {
                self.rewrite(subject, false);
                // The arms start from the state that the subject leaves.
                if !subject.changed_bindings().is_empty() {
                    self.bind(subject);
                }
                if value_branches {
                    *branches = normalize_case_branches(self.provider, branches, self.ids);
                }
            }
            _ => {}
        }
    }

    /// `target` with its indexes settled, so that it may be read and then
    /// written.
    /// REQ-CG-0038
    pub(super) fn settled_place(&mut self, target: &Place) -> Place {
        let mut target = target.clone();
        for index in target.indexes_mut() {
            self.rewrite(index, false);
            if !index.is_compile_time_constant() {
                self.bind(index);
            }
        }
        target
    }

    /// An assigned place and its value: the indexes of the place are evaluated
    /// before the value, in order, and the place takes the value once it was
    /// evaluated, so an index outside it stops the program after the value. A `root` value stays.
    /// REQ-CG-0038, REQ-CG-0039
    pub(super) fn assignment(&mut self, target: &Place, value: &Expr, root: bool) -> (Place, Expr) {
        let lends = !root && lends_named_part(target, value);
        let mut settled = target.clone();
        let acts = |index: &Expr| !index.is_harmless_value();
        if needs_step(value)
            || !value.changed_bindings().is_empty()
            || target.indexes().into_iter().any(acts)
        {
            settled = self.settled_place(target);
        }
        let mut value = value.clone();
        self.rewrite(&mut value, root);
        if lends {
            self.bind(&mut value);
        }
        (settled, value)
    }
}
