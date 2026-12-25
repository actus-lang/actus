//! What each form of expression hands over (ADR-0148, step M1).
//!
//! REQ-CG-0082: the record of a node is made from its form and from the records of its parts. The
//! record of a call is what its action says.

use crate::ast::{BinaryOp, Expr, HeldType, Holding, TypeName, UnaryOp};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;

use super::recording::handed_value;
use super::table::NodeYield;

/// What an action that the analysis has judged hands over; `None` when its type names no
/// declaration, so its node gets no record (REQ-CG-0049).
pub(in crate::semantic) type Handed = Option<NodeYield>;

impl Analyzer {
    /// What the call at `span` hands over when its action makes a value of `type_name`: nothing
    /// when the type is `Void`.
    /// REQ-CG-0051, REQ-CG-0052
    pub(in crate::semantic) fn call_makes(
        &mut self,
        span: SourceSpan,
        type_name: TypeName,
    ) -> Handed {
        let handed = handed_value(&type_name);
        self.inferred_expression_types.insert(self.expression_cache_key(span), type_name);
        handed
    }

    /// Records the call `call`, which its action judged and which hands over `handed`. Where control
    /// leaves an operand of the call, the action never takes place and `handed` is what its form
    /// names.
    /// REQ-CG-0080, REQ-CG-0051
    pub(in crate::semantic) fn record_call(&self, call: &Expr, handed: Handed) {
        let recorded = match call.always_leaves() {
            true => Some(NodeYield::Leaves { named: handed.and_then(NodeYield::named_type) }),
            false => handed,
        };
        if let Some(recorded) = recorded {
            self.record(call.id(), recorded);
        }
    }

    /// What `expression` hands over, or, where control leaves a part of it, what its form names:
    /// the parts have their records. `None` when the type names no declaration.
    /// REQ-CG-0082
    pub(super) fn handed_by_form(&self, expression: &Expr) -> Handed {
        match expression {
            Expr::If { .. } | Expr::Case { .. } => self.conditional_yield(expression),
            Expr::Call { .. } => self.recorded(expression.id()),
            _ => self.yield_of_form(expression, &|part| Some(self.yield_of(part))),
        }
    }

    /// What `expression`, which is no conditional and no call, hands over when `part` says what
    /// each part of it does. A view hands over what the expression inside it does
    /// (REQ-CG-0054): `ref (if a { 3 } else { 4 })` in a place of the type `u8` observes the `u8`
    /// that the `if` is.
    /// REQ-CG-0082
    pub(in crate::semantic) fn yield_of_form(
        &self,
        expression: &Expr,
        part: &dyn Fn(&Expr) -> Handed,
    ) -> Handed {
        let span = expression.span();
        match expression {
            Expr::Identifier { name, .. } => self.named_yield(name, span),
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => part(expression),
            Expr::BoolLiteral { .. } => language_value("Bool", span),
            Expr::StringLiteral { .. } => language_value("String", span),
            Expr::BufferLiteral { .. } => language_value("Buffer", span),
            Expr::Integer { suffix, .. } => {
                language_value(suffix.as_deref().unwrap_or("Int"), span)
            }
            Expr::FloatLiteral { suffix, .. } => {
                language_value(suffix.as_deref().unwrap_or("f64"), span)
            }
            Expr::Unary { .. } | Expr::Binary { .. } => match number_operand(expression) {
                Some(operand) => part(operand).map(owned),
                None => language_value("Bool", span),
            },
            Expr::Cast { target, .. } => handed_value(target),
            Expr::Try { expression: result, .. } => {
                let carrier = part(result)?.named_type()?;
                handed_value(&carrier.ty.arguments().first()?.type_name(span))
            }
            Expr::StructLit { resolved_type, .. } => handed_value(resolved_type.as_ref()?),
            Expr::Constructor { enum_type, .. } => handed_value(enum_type),
            Expr::FieldAccess { object, field, .. } => self.field_yield(part(object)?, field, span),
            Expr::Index { target, .. } => self.element_yield(part(target)?, span),
            Expr::If { .. } | Expr::Case { .. } | Expr::Call { .. } | Expr::DottedCall { .. } => {
                None
            }
        }
    }

    /// What the name `name` hands over: the number of a const generic parameter, the value of a
    /// participant, or the one of a constant, which no scope owns (REQ-OWN-0119). Making the record
    /// is no use of the participant.
    /// REQ-CG-0082
    pub(super) fn named_yield(&self, name: &str, span: SourceSpan) -> Handed {
        if self.is_const_generic_parameter(name) {
            return language_value("Usize", span);
        }
        let declared = match self.declared_binding(name) {
            Some(index) => self.binding_type_names.get(&index),
            None => self.constant_type(name),
        };
        handed_value(declared?)
    }

    /// What the field `field` of a participant that `object` hands over does. Whether the field
    /// observes is said by its declaration, not by the record.
    /// REQ-CG-0082
    pub(super) fn field_yield(&self, object: NodeYield, field: &str, span: SourceSpan) -> Handed {
        let object = self.spelled(object.named_type()?, span);
        handed_value(&self.specialized_field_type(&object, field)?)
    }

    /// What an element of the array that `target` hands over does, held as the slot of the array
    /// says; a `Buffer` holds bytes. A box has the elements of its contents (REQ-STD-0020).
    /// REQ-CG-0082
    pub(super) fn element_yield(&self, target: NodeYield, span: SourceSpan) -> Handed {
        let target = self.contents_type(target.named_type()?.type_name(span));
        match target.arguments.first() {
            Some(element) => handed_value(element),
            None => language_value("u8", span),
        }
    }
}

/// An owned value of the type `name` of the language.
fn language_value(name: &str, span: SourceSpan) -> Handed {
    handed_value(&TypeName::builtin(name, Vec::new(), None, span))
}

/// The value that an operator computes from a number: one of the same type, which it makes.
fn owned(number: NodeYield) -> NodeYield {
    let made = |held: HeldType| HeldType { holding: Holding::Owned, ..held };
    match number {
        NodeYield::Value(held) => NodeYield::Value(made(held)),
        NodeYield::Leaves { named } => NodeYield::Leaves { named: named.map(made) },
        NodeYield::Nothing => NodeYield::Nothing,
    }
}

/// The operand whose type the number has that `operator` computes: the value that is shifted, or
/// the first operand that is no literal, since a literal takes the type of the operand beside it
/// (REQ-CG-0055). `None` for an operator that gives a `Bool`.
/// REQ-CG-0082
fn number_operand(operator: &Expr) -> Option<&Expr> {
    match operator {
        Expr::Unary { operator: UnaryOp::LogicalNot, .. } => None,
        Expr::Unary { expression, .. } => Some(expression),
        Expr::Binary { operator: BinaryOp::LogicalAnd | BinaryOp::LogicalOr, .. } => None,
        Expr::Binary { operator, .. } if operator.is_comparison() => None,
        Expr::Binary { left, operator, right, .. } => {
            let shifts = !operator.requires_same_operand_type();
            let literal = !shifts && left.is_plain_numeric_literal();
            Some(if literal { right } else { left })
        }
        _ => None,
    }
}
