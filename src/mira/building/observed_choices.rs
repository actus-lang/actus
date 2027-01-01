//! What a choice means whose value is only observed: what an arm names keeps its owner, and what
//! an arm makes has an owner that stays as long as the choice is observed.

use std::collections::BTreeSet;

use crate::ast::{Block, CaseBody, Expr, Holding, IfBranch, NodeId, Pattern, Role, Stmt};
use crate::lexer::SourceSpan;
use crate::mira::action::{Origin, Rvalue, StatementKind};
use crate::mira::body::LocalId;
use crate::mira::place::Place;
use crate::semantic::{NodeYield, sub_patterns};

use super::bodies::{BodyBuilder, Stop};
use super::choices::{Receiver, is_choice};
use super::operands::Taking;
use super::scopes::Stay;

/// The temporaries of a choice that is observed.
#[derive(Clone)]
pub(super) struct Kept {
    /// What the action observes: the owner, where every arm makes its value, and a view of what
    /// the arm that is taken names or makes otherwise.
    target: LocalId,
    /// Owns what an arm makes.
    owner: LocalId,
    /// The values that the arms make.
    made: BTreeSet<NodeId>,
}

impl BodyBuilder<'_> {
    /// The value of the choice `expression` for an action that observes it. What an arm makes stays
    /// as long as `stay` says.
    /// REQ-CG-0105, REQ-CG-0108, REQ-CLEAN-0082
    pub(super) fn observed_choice(
        &mut self,
        expression: &Expr,
        stay: Stay,
    ) -> Result<LocalId, Stop> {
        let (ty, span) = (self.value_of(expression)?.ty, expression.span());
        if self.body.is_scalar(ty) {
            return self.temporary_value(expression, Taking::Owned);
        }
        let mut arms = Arms { builder: self, inner: Vec::new(), made: BTreeSet::new(), names: 0 };
        arms.choice(expression);
        let Arms { made, names, .. } = arms;
        let mut temporary = |role| self.temporary(stay, (ty, role), span);
        let (owner, target) = match (made.is_empty(), names) {
            (false, 0) => {
                let owner = temporary(Role::Erg);
                (owner, owner)
            }
            (false, _) => (temporary(Role::Erg), temporary(Role::Abs)),
            (true, _) => {
                let view = temporary(Role::Abs);
                (view, view)
            }
        };
        self.choice(expression, &Receiver::Kept(Kept { target, owner, made }))?;
        Ok(target)
    }

    /// Hands the value `expression` of an arm to the temporaries `kept`.
    /// REQ-CG-0108
    pub(super) fn keep(
        &mut self,
        expression: &Expr,
        kept: &Kept,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        let Kept { target, owner, made } = kept;
        match expression {
            Expr::Borrow { expression, .. } => self.keep(expression, kept, span),
            _ if is_choice(expression) => self.choice(expression, &Receiver::Kept(kept.clone())),
            _ if !made.contains(&expression.id()) => {
                self.give(Place::whole(*target), (expression, Taking::Observed(None)), span)
            }
            _ => {
                self.give(Place::whole(*owner), (expression, Taking::Owned), span)?;
                if owner != target {
                    let view = self.taken(Place::whole(*owner), Taking::Observed(None));
                    let (target, value) = (Place::whole(*target), Rvalue::Use(view));
                    let assign = StatementKind::Assign { target, value };
                    self.act(assign, span, Origin::Conditional(span));
                }
                Ok(())
            }
        }
    }
}

/// What the arms of a choice hand over, found before the first of them is written.
struct Arms<'a, 'b> {
    builder: &'a BodyBuilder<'b>,
    /// The names that the arms declare, and whether each of them owns what it names. No name is
    /// declared again where it is known already, so the last one of a name is the one that is read.
    inner: Vec<(String, bool)>,
    made: BTreeSet<NodeId>,
    /// How many arms name a value that has an owner.
    names: usize,
}

impl Arms<'_, '_> {
    fn choice(&mut self, expression: &Expr) {
        match expression {
            Expr::If { then_branch, else_branch, .. } => {
                self.block(then_branch);
                match else_branch {
                    Some(IfBranch::Block(block)) => self.block(block),
                    Some(IfBranch::ElseIf(nested)) => self.choice(nested),
                    None => {}
                }
            }
            Expr::Case { branches, .. } => {
                for branch in branches {
                    if let Pattern::Variant { payload, .. } = &branch.pattern {
                        for written in sub_patterns(payload) {
                            let owns = self.is_owned(written.binding.id);
                            self.inner.push((written.binding.name.clone(), owns));
                        }
                    }
                    match &branch.body {
                        CaseBody::Block(block) => self.block(block),
                        CaseBody::Expression(value) => self.value(value),
                    }
                }
            }
            _ => {}
        }
    }

    fn block(&mut self, block: &Block) {
        for statement in &block.statements {
            if let Stmt::OwnerDecl { name, role, origin, initializer, .. } = statement {
                let role = self.builder.declared_role(role, origin, initializer);
                self.inner.push((name.clone(), role != Role::Abs));
            }
        }
        match block.statements.last() {
            Some(Stmt::Expression { expression, .. }) => self.value(expression),
            Some(last) => last.if_value().iter().for_each(|value| self.choice(value)),
            None => {}
        }
    }

    /// An arm makes the value that it takes out of what it owns itself, and one that an action
    /// hands over to it. What it names beside that, or is given to observe, has an owner.
    /// REQ-CG-0108, REQ-CLEAN-0082
    fn value(&mut self, expression: &Expr) {
        let makes = match expression {
            Expr::Borrow { expression, .. } => return self.value(expression),
            _ if is_choice(expression) => return self.choice(expression),
            _ => match expression.place_root() {
                Some(root) => {
                    let named = self.inner.iter().rev().find(|(name, _)| name == root);
                    named.is_some_and(|(_, owns)| *owns)
                }
                None => self.is_owned(expression.id()),
            },
        };
        match (makes, self.builder.handed(expression.id())) {
            (_, NodeYield::Nothing | NodeYield::Leaves { .. }) => {}
            (true, _) => {
                self.made.insert(expression.id());
            }
            (false, _) => self.names += 1,
        }
    }

    fn is_owned(&self, node: NodeId) -> bool {
        let handed = self.builder.handed(node);
        matches!(handed, NodeYield::Value(held) if held.holding == Holding::Owned)
    }
}
