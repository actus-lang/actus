//! The record of an unsuffixed numeric literal (ADR-0148, step M1).
//!
//! REQ-CG-0055, REQ-CG-0058: such a literal takes the type of the place that receives it
//! (ADR-0119), so its own visit makes no record: the action that receives it
//! does. A literal is written as a chain, the digits under any number of `-`
//! (`-1`), and every node of the chain has the record of the literal. A
//! floating literal is its digits alone.

use std::collections::BTreeSet;

use crate::ast::{
    DeclarationIdentity, Expr, HeldType, Holding, NodeIds, PrimitiveType, Program, Rewriting,
    TypeName, primitive_type,
};
use crate::semantic::analyzer::{Analyzer, is_integer_type_name};
use crate::semantic::views::borrowed_value;

use super::faults::{Arms, arm_ends, arm_values};
use super::recording::handed_value;
use super::table::{BodyTypes, NodeYield, ProgramTypes};

impl Analyzer {
    /// REQ-CG-0055, REQ-CG-0058: records the unsuffixed numeric literal
    /// `literal` as a value of `type_name`, the type that the place that
    /// receives it gives it. With no type the place gives none: the literal is
    /// an `Int`, or an `f64` when it is a floating literal, unless an action
    /// recorded it before. Any other expression is left alone.
    pub(in crate::semantic) fn settle_literal(&self, literal: &Expr, type_name: Option<&TypeName>) {
        if !literal.is_plain_numeric_literal() {
            return;
        }
        let handed = match type_name {
            Some(type_name) => {
                let owned = TypeName { reference_role: None, ..type_name.clone() };
                let Some(handed) = handed_value(&owned) else { return };
                handed
            }
            None if self.recorded(literal.id()).is_some() => return,
            None => owned_default(literal),
        };
        self.record_literal_chain(literal, handed);
    }

    /// Records every node of the chain that `literal` is written as.
    fn record_literal_chain(&self, literal: &Expr, handed: NodeYield) {
        self.record(literal.id(), handed);
        if let Expr::Grouping { expression, .. } | Expr::Unary { expression, .. } = literal {
            self.record_literal_chain(expression, handed);
        }
    }

    /// REQ-CG-0055, REQ-CG-0058: an operand of `expression` that is an
    /// unsuffixed literal and that the judgement of `expression` gave no type
    /// is an `Int` or an `f64`: the place that receives it gives none.
    pub(super) fn settle_received_literals(&self, expression: &Expr) {
        let operands = match expression {
            Expr::Binary { left, right, .. } => vec![left.as_ref(), right.as_ref()],
            _ => expression.evaluated_parts(),
        };
        operands.into_iter().for_each(|operand| self.settle_literal(operand, None));
    }

    /// REQ-CG-0055, REQ-CG-0054: an arm of the `if` or `case` `conditional`
    /// that stays hands the value of the conditional to the place that
    /// receives it. An arm value that is an unsuffixed literal takes the type
    /// of the conditional (REQ-TYPE-0056, REQ-TYPE-0064), and is an `Int` or
    /// an `f64` where no place receives the value; an `if` that ends an arm as its value and has no type of
    /// its own (REQ-OWN-0111) hands over what the conditional does, and so do
    /// its arms. A conditional without a record waits for the one that
    /// receives it.
    /// REQ-CG-0057: in an instance that gives `Void` to a type parameter, a conditional that hands
    /// over a value of that parameter hands over nothing, and so does each of its arms.
    pub(super) fn settle_arm_values(&self, conditional: &Expr) {
        let Some(handed) = self.recorded(conditional.id()) else { return };
        let received = matches!(handed, NodeYield::Value(_))
            || self.void_participants.contains(&conditional.id());
        self.hand_to_arms(conditional, received.then_some(handed));
    }

    /// Records the expressions that end the arms of `conditional` as their
    /// values and have no record yet: `received` is the value that the
    /// conditional hands over, when it hands one over. The value that an arm
    /// that leaves is written with is recorded the way the others are.
    fn hand_to_arms(&self, conditional: &Expr, received: Option<NodeYield>) {
        let taken = match received {
            Some(NodeYield::Value(held)) => {
                Some(NodeYield::Value(HeldType { ty: held.ty, holding: Holding::Owned }))
            }
            _ => None,
        };
        let staying = arm_values(conditional).into_iter().map(Expr::id).collect::<BTreeSet<_>>();
        for value in arm_ends(conditional, Arms::Written) {
            if self.recorded(value.id()).is_some() {
                continue;
            }
            // An arm that leaves receives nothing from the conditional, so what it is written
            // with after it has left is judged by itself.
            let received = received.filter(|_| staying.contains(&value.id()));
            if value.is_plain_numeric_literal() {
                let taken = taken.filter(|_| received.is_some());
                self.record_literal_chain(value, taken.unwrap_or_else(|| owned_default(value)));
            } else if let Expr::If { .. } = value {
                let handed = received.unwrap_or_else(|| self.unreached_yield(value));
                self.record(value.id(), handed);
                self.settle_arm_values(value);
            }
        }
    }

    /// What the `if` `unreached`, which stands after its arm has left, would hand over: the value
    /// of the type that its own arms have, or nothing.
    /// REQ-CG-0050
    fn unreached_yield(&self, unreached: &Expr) -> NodeYield {
        self.joined_arms(unreached).unwrap_or(NodeYield::Nothing)
    }

    /// Whether `expression` is, or observes, a conditional whose arm, or an arm of that arm, hands
    /// over a literal that takes the type `held` of the place that receives it: the arms alone do
    /// not say that type.
    /// REQ-CG-0055
    pub(super) fn takes_the_type_of_its_place(&self, expression: &Expr, held: HeldType) -> bool {
        let name = held.type_name(expression.span()).name;
        let number = is_integer_type_name(&name)
            || matches!(primitive_type(&name), Some(PrimitiveType::Float { .. }));
        number
            && arm_values(borrowed_value(expression)).into_iter().any(|arm| {
                arm.is_plain_numeric_literal() || self.takes_the_type_of_its_place(arm, held)
            })
    }
}

/// REQ-CG-0058, REQ-CG-0061: writes the type that the place gave it at every unsuffixed numeric
/// literal of a verb or a method of `program`, as `types` records it, so the program that is
/// lowered says the type of the literal where it stands. A literal without a suffix is an `Int`,
/// or an `f64`, there.
pub(in crate::semantic) fn write_literal_types(program: &mut Program, types: &ProgramTypes) {
    program.for_each_verb_mut(|owner, verb| {
        if let Some(records) = types.body(owner) {
            verb.rewrite_body(&mut LiteralTypes { records });
        }
    });
}

/// The records of the owner whose numeric literals are written.
struct LiteralTypes<'a> {
    records: &'a BodyTypes,
}

impl Rewriting for LiteralTypes<'_> {
    fn expression(&mut self, expression: &mut Expr, _ids: &mut NodeIds) {
        let default = owned_default_name(expression);
        let (Expr::Integer { suffix: suffix @ None, id, .. }
        | Expr::FloatLiteral { suffix: suffix @ None, id, .. }) = expression
        else {
            return;
        };
        let Some(NodeYield::Value(held)) = self.records.recorded(*id) else { return };
        if let DeclarationIdentity::Builtin { name } = held.ty.declaration().identity()
            && name != default
        {
            *suffix = Some(name.clone());
        }
    }
}

/// REQ-CG-0055, REQ-CG-0058: an owned `Int`, or an owned `f64` for a floating
/// literal: the type of a literal that takes none from its place.
pub(super) fn owned_default(literal: &Expr) -> NodeYield {
    let default = TypeName::builtin(owned_default_name(literal), Vec::new(), None, literal.span());
    handed_value(&default).expect("`Int` and `f64` are types of the language")
}

/// The name of the type of `literal` where no place gives it one.
fn owned_default_name(literal: &Expr) -> &'static str {
    if literal.is_plain_float_literal() { "f64" } else { "Int" }
}
