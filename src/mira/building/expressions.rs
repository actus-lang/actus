//! The value that an expression makes.

use crate::ast::{Argument, Expr, NodeId, StructFieldInit, TypeId};
use crate::lexer::SourceSpan;
use crate::mira::action::Rvalue;
use crate::mira::place::Place;
use crate::semantic::{Callee, LanguageAction, Resolution, ResolvedCall};

use super::actions::Making;
use super::bodies::{BodyBuilder, MissingRecord, Stop};
use super::choices::{Receiver, is_choice};
use super::operands::Taking;
use super::places::is_place;

impl BodyBuilder<'_> {
    /// Puts the value of `expression` at `target`, which takes it as `taking` says. Each arm of a
    /// choice puts its own one there. An action that observes a choice takes it from
    /// `observed_choice`, where what an arm makes has an owner. What the action needs besides its
    /// value ends right behind it, unless the place reaches into it.
    /// REQ-CG-0108, REQ-CG-0113, REQ-CLEAN-0040, REQ-CLEAN-0101
    pub(super) fn give(
        &mut self,
        target: Place,
        (expression, taking): (&Expr, Taking),
        span: SourceSpan,
    ) -> Result<(), Stop> {
        let made = self.value_of(expression)?;
        match expression {
            Expr::Binary { left, operator, right, span, .. } if operator.is_logical() => {
                self.logical_value(target, (left, *operator, right), *span)
            }
            _ if is_choice(expression) => {
                debug_assert!(
                    !taking.reaches() || self.body.is_value(made.ty),
                    "an observed choice"
                );
                self.choice(expression, &Receiver::Place { target, taking })
            }
            _ if taking.reaches() && !self.is_read(made.ty, taking) => {
                self.put_made(target, expression, taking)
            }
            _ => self.in_scope(span, |builder| builder.put_made(target, expression, taking)),
        }
    }

    /// Whether a place that takes a value of the type `ty` as `taking` says has the value itself and
    /// nothing of its owner: one of a scalar or a `String` is read, unless it is lent.
    fn is_read(&self, ty: TypeId, taking: Taking) -> bool {
        self.body.is_value(ty) && !matches!(taking, Taking::Lent(_))
    }

    /// The action that makes the value is where `expression` is written, so that a program that
    /// stops there says where.
    /// REQ-CG-0101
    fn put_made(&mut self, target: Place, expression: &Expr, taking: Taking) -> Result<(), Stop> {
        let making = self.making(expression, taking)?;
        self.put(Some(target), making, expression.span());
        Ok(())
    }

    /// The action that makes the value of `expression`, for a place that takes it as `taking`
    /// says.
    pub(super) fn making(&mut self, expression: &Expr, taking: Taking) -> Result<Making, Stop> {
        let made = self.value_of(expression)?;
        if is_place(expression) && self.constant(expression).is_none() {
            let part = self.part(expression, taking)?;
            return Ok(Making::Value(Rvalue::Use(part)));
        }
        let is_whole = self.constant(expression).is_some()
            || makes_in_steps(expression)
            || matches!(expression, Expr::Borrow { .. });
        if is_whole || !taking.takes_directly(made.ty) {
            return self
                .operand(expression, taking)
                .map(|operand| Making::Value(Rvalue::Use(operand)));
        }
        match expression {
            Expr::Call { arguments, span, id, .. } => match self.named.of_node(*id) {
                Some(Resolution::Call(ResolvedCall {
                    callee: Callee::Language(LanguageAction::Box(contents)),
                    ..
                })) => self.boxed(*contents, arguments, *span),
                _ => self.call(*id, arguments, *span),
            },
            _ => self.rvalue(expression, made.ty).map(Making::Value),
        }
    }

    /// The value of the type `ty` that `expression`, which is no call, makes of its operands.
    fn rvalue(&mut self, expression: &Expr, ty: TypeId) -> Result<Rvalue, Stop> {
        let missing = |what| Err(MissingRecord { what, span: expression.span() }.into());
        match expression {
            Expr::Unary { operator, expression, .. } => {
                let operand = self.operand(expression, Taking::Owned)?;
                Ok(Rvalue::Unary { operator: *operator, operand })
            }
            Expr::Binary { left, operator, right, .. } => {
                let sides = [(&**left, Taking::Observed(None)), (&**right, Taking::Observed(None))];
                let mut sides = self.operands(&sides)?.into_iter();
                match (sides.next(), sides.next()) {
                    (Some(left), Some(right)) => {
                        Ok(Rvalue::Binary { operator: *operator, left, right })
                    }
                    _ => missing("the sides of an operator"),
                }
            }
            Expr::Cast { expression, .. } => {
                let operand = self.operand(expression, Taking::Owned)?;
                Ok(Rvalue::Cast { operand, target: ty })
            }
            Expr::BufferLiteral { length, .. } => {
                let length = self.operand(length, Taking::Owned)?;
                Ok(Rvalue::Buffer { length, ty })
            }
            Expr::StructLit { fields, span, .. } => self.struct_value(ty, fields, *span),
            Expr::Constructor { arguments, span, id, .. } => {
                self.variant_value((*id, ty), arguments, *span)
            }
            _ => missing("the value of an expression"),
        }
    }

    /// The variant that the constructor `node` of the enum `ty` names, with the values that
    /// `arguments` gives to its payload slots. An argument for a slot that holds nothing is evaluated
    /// where it stands, and nothing of it is stored.
    /// REQ-CG-0092, REQ-CG-0057
    fn variant_value(
        &mut self,
        (node, ty): (NodeId, TypeId),
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Rvalue, Stop> {
        let named = self.variant_of(node, span)?.clone();
        let held =
            named.slots.iter().map(|slot| self.declarations.payload(ty, named.variant, *slot));
        let held = held.collect::<Option<Vec<_>>>();
        let held = held.ok_or(MissingRecord { what: "the declaration of a slot", span })?;
        let parts = arguments.iter().zip(held.iter().copied());
        let parts = parts.map(|(argument, slot)| (&argument.expression, Taking::of_part(slot)));
        let operands = self.operands(&parts.collect::<Vec<_>>())?;
        let slots = named.slots.into_iter().zip(operands).zip(held);
        let slots = slots.filter(|(_, held)| !held.holds_nothing()).map(|(slot, _)| slot).collect();
        Ok(Rvalue::Variant { ty, variant: named.variant, slots })
    }

    /// The value of the struct or the pack `ty` whose fields `fields` gives.
    fn struct_value(
        &mut self,
        ty: TypeId,
        fields: &[StructFieldInit],
        span: SourceSpan,
    ) -> Result<Rvalue, Stop> {
        let slots = fields.iter().map(|field| self.declarations.field(ty, &field.name));
        let slots = slots.collect::<Option<Vec<_>>>();
        let slots = slots.ok_or(MissingRecord { what: "the declaration of a field", span })?;
        let parts =
            fields.iter().zip(&slots).map(|(field, slot)| (&field.value, Taking::of_part(*slot)));
        let operands = self.operands(&parts.collect::<Vec<_>>())?;
        let given = fields.iter().map(|field| field.name.clone()).zip(operands).collect();
        Ok(Rvalue::Struct { ty, fields: given })
    }
}

/// Whether several blocks make the value of `expression`, so that no one action does.
pub(super) fn makes_in_steps(expression: &Expr) -> bool {
    is_choice(expression)
        || matches!(expression, Expr::Try { .. })
        || matches!(expression, Expr::Binary { operator, .. } if operator.is_logical())
}
