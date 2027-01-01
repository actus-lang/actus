//! The actions that a statement means.

use crate::ast::{BinaryOp, Block, Expr, HeldType, Holding, Place as WrittenPlace, Role, Stmt};
use crate::lexer::SourceSpan;
use crate::mira::action::{Operand, Origin, Rvalue, TerminatorKind};
use crate::mira::body::LocalKind;
use crate::mira::place::Place;
use crate::semantic::NodeYield;

use super::actions::Making;
use super::bodies::{BodyBuilder, Unbuilt};
use super::operands::Taking;
use super::places::is_place;

impl BodyBuilder<'_> {
    /// The actions of `block`. What stands after the point where control leaves never happens.
    pub(super) fn block(&mut self, block: &Block) -> Result<(), Unbuilt> {
        self.in_scope(block.span, |builder| {
            for statement in &block.statements {
                if builder.open.is_some() {
                    builder.statement(statement)?;
                }
            }
            Ok(())
        })
    }

    fn statement(&mut self, statement: &Stmt) -> Result<(), Unbuilt> {
        let unbuilt = |form, span| Err(Unbuilt { form, span });
        match statement {
            Stmt::OwnerDecl { role, name, initializer, span, id, origin, .. } => {
                let held = self.value_of(*id, *span)?;
                let kind = match origin.is_generated() {
                    true => LocalKind::Temporary,
                    false => LocalKind::Binding { name: name.clone() },
                };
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
            Stmt::Expression { expression, span, .. }
                if self.handed(expression.id()) == NodeYield::Nothing =>
            {
                self.in_scope(*span, |builder| builder.performed(expression))
            }
            Stmt::Expression { expression, span, .. } => {
                let taking =
                    if is_place(expression) { Taking::Observed(None) } else { Taking::Whole };
                let unread =
                    |builder: &mut Self| builder.temporary_value(expression, taking).map(|_| ());
                self.in_scope(*span, unread)
            }
            Stmt::Return { value, span, .. } => self.returned(value, *span),
            Stmt::Drop { name, span, .. } => self.dropped(name, *span),
            Stmt::Block(block) => self.block(block),
            Stmt::If { span, .. } => unbuilt("an `if`", *span),
            Stmt::Loop(block) => unbuilt("a `loop`", block.span),
            Stmt::ForRange { span, .. } | Stmt::ForArray { span, .. } => unbuilt("a `for`", *span),
            Stmt::Break { span, .. } | Stmt::Continue { span, .. } => {
                unbuilt("a `break` or a `continue`", *span)
            }
        }
    }

    /// The declaration of a binding with `role` that holds `held`. What an `abs` binding observes
    /// and nothing else owns stays as long as the binding (REQ-CLEAN-0082), so it is a local of the
    /// same scope.
    fn binding(
        &mut self,
        (kind, name): (LocalKind, &str),
        (role, held): (&Role, HeldType),
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), Unbuilt> {
        let slot = match role {
            Role::Abs => HeldType { holding: Holding::Observed, ..held },
            Role::Erg | Role::Dat | Role::Ins => held.owned(),
        };
        let value = self.making(initializer, Taking::of(slot))?;
        let local = self.local(kind, (held.ty, role.clone()), span);
        self.put(Some(Place::whole(local)), value, span);
        self.name(name, local);
        Ok(())
    }

    fn assignment(
        &mut self,
        target: &WrittenPlace,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), Unbuilt> {
        let target = self.place(&target.to_expr())?;
        let slot = target.slot(&self.body);
        let slot = slot.ok_or(Unbuilt { form: "a target without a type", span })?;
        let given = self.making(value, Taking::of(slot))?;
        self.put(Some(target), given, span);
        Ok(())
    }

    /// Changes the scalar at `target` by `operator` and `value`. The scalar is read first.
    /// REQ-CG-0106
    fn compound_assignment(
        &mut self,
        (target, operator): (&WrittenPlace, BinaryOp),
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), Unbuilt> {
        let written = target.to_expr();
        let target = self.place(&written)?;
        let mut left = Operand::Read(target.clone());
        if self.is_unsettled(&written, &[value]) {
            let slot = target.slot(&self.body);
            let slot = slot.ok_or(Unbuilt { form: "a target without a type", span })?;
            let read = self.local(LocalKind::Temporary, (slot.ty, Role::Erg), written.span());
            let read = Place::whole(read);
            self.put(Some(read.clone()), Making::Value(Rvalue::Use(left)), written.span());
            left = Operand::Read(read);
        }
        let right = self.operand(value, Taking::Owned)?;
        self.put(Some(target), Making::Value(Rvalue::Binary { operator, left, right }), span);
        Ok(())
    }

    /// Hands `value` to the caller. The storage of every scope ends on the way out.
    /// REQ-CG-0103
    fn returned(&mut self, value: &Expr, span: SourceSpan) -> Result<(), Unbuilt> {
        self.in_scope(span, |builder| {
            if let Some(result) = builder.body.result().map(Place::whole) {
                let slot = result.slot(&builder.body);
                let slot = slot.ok_or(Unbuilt { form: "a result without a type", span })?;
                let given = builder.making(value, Taking::of(slot))?;
                builder.put(Some(result), given, span);
            }
            builder.leave_scopes(0);
            builder.terminate(TerminatorKind::Return, span, Origin::Written);
            Ok(())
        })
    }

    /// Ends the owner `name`. A scalar has nothing to end.
    fn dropped(&mut self, name: &str, span: SourceSpan) -> Result<(), Unbuilt> {
        let unknown = Unbuilt { form: "a `drop` of no participant", span };
        let place = self.named(name).map(Place::whole).ok_or(unknown)?;
        self.ended(place, span)
    }
}
