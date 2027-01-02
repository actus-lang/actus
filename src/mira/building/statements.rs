//! The actions that a statement means.

use crate::ast::{
    BinaryOp, BindingOrigin, Block, Expr, HeldType, Holding, Place as WrittenPlace, Role, Stmt,
};
use crate::lexer::SourceSpan;
use crate::mira::action::{Operand, Origin, Rvalue, TerminatorKind};
use crate::mira::body::LocalKind;
use crate::mira::place::Place;
use crate::semantic::{Callee, LanguageAction, NodeYield, Resolution};

use super::actions::Making;
use super::bodies::{BodyBuilder, MissingRecord, Stop};
use super::choices::{Receiver, is_choice};
use super::expressions::makes_in_steps;
use super::loops::Leaving;
use super::operands::Taking;

impl BodyBuilder<'_> {
    /// The actions of `block`. What stands after the point where control leaves never happens.
    pub(super) fn block(&mut self, block: &Block) -> Result<(), Stop> {
        self.in_scope(block.span, |builder| builder.statements(&block.statements))
    }

    /// The actions of `statements` in the scope that is open.
    /// REQ-CG-0041
    pub(super) fn statements(&mut self, statements: &[Stmt]) -> Result<(), Stop> {
        for statement in statements {
            if self.open.is_some() {
                self.statement(statement)?;
            }
        }
        Ok(())
    }

    pub(super) fn statement(&mut self, statement: &Stmt) -> Result<(), Stop> {
        match statement {
            Stmt::OwnerDecl { role, name, initializer, span, id, origin, .. } => {
                self.value_of(initializer)?;
                let held = self.held_by(*id, *span)?;
                let kind = match origin.is_generated() {
                    true => LocalKind::Temporary,
                    false => LocalKind::Binding { name: name.clone() },
                };
                if *origin == BindingOrigin::Read {
                    let read = self.read_local(kind, held.ty, *span);
                    self.give(Place::whole(read), (initializer, Taking::Read), *span)?;
                    self.name(name, read);
                    return Ok(());
                }
                let role = self.declared_role(role, origin, initializer);
                self.binding((kind, name), (role, held), initializer, *span)
            }
            Stmt::Assignment { target, value, span, .. } => {
                self.in_scope(*span, |builder| builder.assignment(target, value, *span))
            }
            Stmt::CompoundAssignment { target, operator, value, span, .. } => {
                self.in_scope(*span, |builder| {
                    builder.compound_assignment((target, operator.binary_operator()), value, *span)
                })
            }
            Stmt::Expression { expression, span, .. } => {
                self.in_scope(*span, |builder| builder.unread(expression))
            }
            Stmt::Return { value, span, .. } => self.returned(value, *span),
            Stmt::Drop { name, span, .. } => self.dropped(name, *span),
            Stmt::Block(block) => self.block(block),
            Stmt::If { condition, then_branch, else_branch, span, .. } => {
                let arms = (then_branch, else_branch.as_ref());
                self.if_taken(condition, arms, &Receiver::Nobody, *span)
            }
            Stmt::Loop(body) => self.endless_loop(body),
            Stmt::ForRange { binding, start, end, body, span, .. } => {
                self.range_loop(binding, (start, end), body, *span)
            }
            Stmt::ForArray { binding, collection, body, span, .. } => {
                self.array_loop(binding, collection, body, *span)
            }
            Stmt::Break { span, .. } => self.leave_turn(Leaving::Break, *span),
            Stmt::Continue { span, .. } => self.leave_turn(Leaving::Continue, *span),
        }
    }

    /// The role of a participant that is declared with `role`. A step that the analysis made and
    /// that is no view holds its value the way it is handed over.
    pub(super) fn declared_role(
        &self,
        role: &Role,
        origin: &BindingOrigin,
        initializer: &Expr,
    ) -> Role {
        match self.handed(initializer.id()) {
            NodeYield::Value(held) if origin.is_generated() && *role != Role::Abs => {
                held.holding.role().unwrap_or(Role::Erg)
            }
            _ => role.clone(),
        }
    }

    /// The declaration of a binding with `role` that holds `held`. What an `abs` binding observes
    /// and nothing else owns stays as long as the binding (REQ-CLEAN-0082), so it is a local of the
    /// same scope and is there before the binding.
    fn binding(
        &mut self,
        (kind, name): (LocalKind, &str),
        (role, held): (Role, HeldType),
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        let slot = match role {
            Role::Abs => HeldType { holding: Holding::Observed, ..held },
            Role::Erg | Role::Dat | Role::Ins => held.owned(),
        };
        let taking = Taking::of(slot);
        let local = match !taking.reaches() || makes_in_steps(initializer) {
            true => {
                let local = self.local(kind, (held.ty, role), span);
                self.give(Place::whole(local), (initializer, taking), span)?;
                local
            }
            false => {
                let value = self.making(initializer, taking)?;
                let local = self.local(kind, (held.ty, role), span);
                self.put(Some(Place::whole(local)), value, initializer.span());
                local
            }
        };
        self.name(name, local);
        Ok(())
    }

    /// Puts `value` at `target`. What the place owns until then ends when the new value is ready, so
    /// an owner whose end acts is ready in a temporary first. A new arena needs nothing to get ready.
    /// REQ-CG-0024, REQ-CG-0025, REQ-CG-0112, REQ-CLEAN-0021, REQ-CLEAN-0036, REQ-CLEAN-0068
    fn assignment(
        &mut self,
        target: &WrittenPlace,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        let target = self.place(&target.to_expr())?;
        let slot = target.slot(&self.body);
        let slot = slot.ok_or(MissingRecord { what: "the type of a target", span })?;
        if !self.ends_by_action(slot.ty) || self.makes_arena(value) {
            return self.give(target, (value, Taking::of(slot)), span);
        }
        let made = Place::whole(self.temporary_value(value, Taking::of(slot))?);
        let value = Rvalue::Use(self.taken(made, Taking::of(slot)));
        self.put(Some(target), Making::Value(value), span);
        Ok(())
    }

    /// Whether `value` is an `Arena[N]()`.
    fn makes_arena(&self, value: &Expr) -> bool {
        let Expr::Call { id, .. } = value.ungrouped() else { return false };
        matches!(self.named.of_node(*id), Some(Resolution::Call(call))
            if call.callee == Callee::Language(LanguageAction::MakeArena))
    }

    /// Changes the scalar at `target` by `operator` and `value`. The scalar is read first.
    /// REQ-CG-0106
    fn compound_assignment(
        &mut self,
        (target, operator): (&WrittenPlace, BinaryOp),
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        let written = target.to_expr();
        let target = self.place(&written)?;
        let mut left = Operand::Read(target.clone());
        if self.is_unsettled(&written, &[value]) {
            let slot = target.slot(&self.body);
            let slot = slot.ok_or(MissingRecord { what: "the type of a target", span })?;
            let read = self.local(LocalKind::Temporary, (slot.ty, Role::Erg), written.span());
            let read = Place::whole(read);
            self.put(Some(read.clone()), Making::Value(Rvalue::Use(left)), written.span());
            left = Operand::Read(read);
        }
        let right = self.operand(value, Taking::Owned)?;
        self.put(Some(target), Making::Value(Rvalue::Binary { operator, left, right }), span);
        Ok(())
    }

    /// Hands `value` to the caller. The storage of every scope ends on the way out. Each arm of a
    /// choice leaves by itself, and the `Ok` that a `?` takes out is handed on in an `Ok`
    /// (REQ-OWN-0121). A value without bytes is evaluated, and the caller makes its own.
    /// REQ-CG-0103, REQ-CG-0108, REQ-CG-0111, REQ-CG-0057
    pub(super) fn returned(&mut self, value: &Expr, span: SourceSpan) -> Result<(), Stop> {
        self.in_scope(span, |builder| {
            if is_choice(value) {
                return builder.choice(value, &Receiver::Caller);
            }
            if builder.body.result().is_none() {
                builder.unread(value)?;
                builder.leave_scopes(0);
                builder.terminate(TerminatorKind::Return, span, Origin::Written);
                return Ok(());
            }
            let unknown = MissingRecord { what: "the result that takes a value", span };
            let result = builder.body.result().map(Place::whole).ok_or(unknown)?;
            let slot = result.slot(&builder.body).ok_or(unknown)?;
            let wrapped = builder.handed(value.id()) != NodeYield::Value(slot.owned());
            match value {
                Expr::Try { expression, span, .. } if wrapped => {
                    let taken = builder.tried(expression, *span)?;
                    builder.returned_outcome("Ok", taken, *span)?;
                }
                _ => builder.give(result, (value, Taking::of(slot)), span)?,
            }
            builder.leave_scopes(0);
            builder.terminate(TerminatorKind::Return, span, Origin::Written);
            Ok(())
        })
    }

    /// Ends the owner `name`. A value has nothing to end.
    fn dropped(&mut self, name: &str, span: SourceSpan) -> Result<(), Stop> {
        let unknown = MissingRecord { what: "the participant of a `drop`", span };
        let place = self.named(name).map(Place::whole).ok_or(unknown)?;
        self.ended(place, span)
    }
}
