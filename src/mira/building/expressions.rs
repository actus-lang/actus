//! The value that an expression makes.

use crate::ast::{Argument, Expr, NodeId, StructFieldInit, TypeId};
use crate::lexer::SourceSpan;
use crate::mira::action::Rvalue;

use super::bodies::{BodyBuilder, Unbuilt};
use super::operands::Taking;
use super::places::is_place;

impl BodyBuilder<'_> {
    /// The value of `expression`, whose operands are ready, for a place that takes it as `taking`
    /// says.
    pub(super) fn rvalue(&mut self, expression: &Expr, taking: Taking) -> Result<Rvalue, Unbuilt> {
        let made = self.value_of(expression.id(), expression.span())?;
        let is_whole = self.constant(expression).is_some()
            || is_place(expression)
            || matches!(expression, Expr::Borrow { .. });
        if is_whole {
            return self.operand(expression, taking).map(Rvalue::Use);
        }
        let unbuilt = |form| Err(Unbuilt { form, span: expression.span() });
        match expression {
            Expr::Unary { operator, expression, .. } => {
                let operand = self.operand(expression, Taking::Owned)?;
                Ok(Rvalue::Unary { operator: *operator, operand })
            }
            Expr::Binary { operator, .. } if operator.is_logical() => unbuilt("`&&` or `||`"),
            Expr::Binary { left, operator, right, .. } => {
                let sides = [(&**left, Taking::Observed(None)), (&**right, Taking::Observed(None))];
                let mut sides = self.operands(&sides)?.into_iter();
                match (sides.next(), sides.next()) {
                    (Some(left), Some(right)) => {
                        Ok(Rvalue::Binary { operator: *operator, left, right })
                    }
                    _ => unbuilt("an operator without two sides"),
                }
            }
            Expr::Cast { expression, .. } => {
                let operand = self.operand(expression, Taking::Owned)?;
                Ok(Rvalue::Cast { operand, target: made.ty })
            }
            Expr::BufferLiteral { length, .. } => {
                let length = self.operand(length, Taking::Owned)?;
                Ok(Rvalue::Buffer { length, ty: made.ty })
            }
            Expr::StructLit { fields, span, .. } => self.struct_value(made.ty, fields, *span),
            Expr::Constructor { arguments, span, id, .. } => {
                self.variant_value((*id, made.ty), arguments, *span)
            }
            Expr::Call { .. } | Expr::DottedCall { .. } => unbuilt("a call"),
            Expr::Try { .. } => unbuilt("`?`"),
            Expr::If { .. } | Expr::Case { .. } => unbuilt("a conditional value"),
            _ => unbuilt("an expression of another form"),
        }
    }

    /// The variant that the constructor `node` of the enum `ty` names, with the values that
    /// `arguments` gives to its payload slots.
    /// REQ-CG-0092
    fn variant_value(
        &mut self,
        (node, ty): (NodeId, TypeId),
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Rvalue, Unbuilt> {
        let named = self.variant_of(node, span)?.clone();
        let held =
            named.slots.iter().map(|slot| self.declarations.payload(ty, named.variant, *slot));
        let held = held.collect::<Option<Vec<_>>>();
        let held = held.ok_or(Unbuilt { form: "a slot that no declaration has", span })?;
        let parts = arguments.iter().zip(held);
        let parts = parts.map(|(argument, slot)| (&argument.expression, Taking::of(slot)));
        let operands = self.operands(&parts.collect::<Vec<_>>())?;
        let slots = named.slots.into_iter().zip(operands).collect();
        Ok(Rvalue::Variant { ty, variant: named.variant, slots })
    }

    /// The value of the struct or the pack `ty` whose fields `fields` gives.
    fn struct_value(
        &mut self,
        ty: TypeId,
        fields: &[StructFieldInit],
        span: SourceSpan,
    ) -> Result<Rvalue, Unbuilt> {
        let slots = fields.iter().map(|field| self.declarations.field(ty, &field.name));
        let slots = slots.collect::<Option<Vec<_>>>();
        let slots = slots.ok_or(Unbuilt { form: "a field that no declaration has", span })?;
        let parts =
            fields.iter().zip(&slots).map(|(field, slot)| (&field.value, Taking::of(*slot)));
        let operands = self.operands(&parts.collect::<Vec<_>>())?;
        let given = fields.iter().map(|field| field.name.clone()).zip(operands).collect();
        Ok(Rvalue::Struct { ty, fields: given })
    }
}
