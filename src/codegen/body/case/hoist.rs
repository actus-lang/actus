//! Hoists the conditional values of a statement into bindings of their own
//! (ADR-0133, REQ-CG-0009 to REQ-CG-0011).
//!
//! An `if` or a `case` is lowered with branches where it is the whole value of
//! a statement (`return`, `erg x = ..`, `x = case ..`). Where it stands inside
//! another expression, as an argument, an operand, a field, an index or a
//! condition, this pass binds it first, `erg __nested_if_N = ..;`, before the
//! statement, so that the taken branch is the only one that acts and the
//! statements of that branch run once. Three rules keep the meaning of the
//! statement:
//!
//! - Evaluation order. When a later sibling is hoisted, every earlier sibling
//!   that is not a literal or a binding read is bound first, in source order.
//! - Short circuit. The right operand of `&&` and `||` is evaluated only when
//!   the left one does not decide. When it holds a conditional value, the
//!   operator becomes a flag and an `if` statement, `erg flag = left; if flag
//!   { flag = right; }`, whose arm is a block where the right operand is
//!   hoisted in turn.
//! - A conditional that a select may compute (`select_safe`) stays in place.
//!
//! The branches of a conditional that a binding or an assignment receives are
//! blocks of their own (REQ-CG-0009): this pass hoists inside them in turn, so
//! that a conditional value inside a branch is bound in that branch and runs
//! only when the branch is taken.

use super::hoist_shapes::{
    argument_is_bindable, collect_indices, expression_span, is_effectful, logical_as_if,
    needs_hoist, replace_indices, two,
};
use super::nested::{normalize_case_branches, normalize_value_block, normalize_value_if_branch};
use crate::ast::{Argument, BinaryOp, Block, Expr, Place, Role, Stmt, StructFieldInit, UnaryOp};
use crate::codegen::select_safe::selects_safely;
use crate::lexer::SourceSpan;

/// Hoists the conditional values of one statement.
pub(super) struct Hoister {
    /// The bindings to declare before the statement, in evaluation order.
    pub(super) owners: Vec<Stmt>,
    /// The conditional that is the whole value of the statement is received
    /// by a binding or an assignment, so its branches are value branches that
    /// this pass hoists inside. A returned conditional lowers its branches as
    /// statements of their own, which hoist by themselves.
    value_root: bool,
}

impl Hoister {
    pub(super) fn new() -> Self {
        Self { owners: Vec::new(), value_root: false }
    }

    /// A hoister for a statement that binds or assigns the value of a
    /// conditional.
    pub(super) fn for_value() -> Self {
        Self { owners: Vec::new(), value_root: true }
    }

    /// `expression` with every conditional value inside it bound first. A
    /// `root` conditional is the whole value of its statement and stays; its
    /// own parts are hoisted. `chain` holds on the way down from a statement
    /// through operators, where every `&&` and `||` becomes an `if`.
    pub(super) fn expression(&mut self, expression: &Expr, root: bool, chain: bool) -> Expr {
        match expression {
            Expr::If { .. } | Expr::Case { .. } => self.conditional_value(expression, root),
            Expr::Binary { left, operator, right, span }
                if matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr)
                    && needs_hoist(right) =>
            {
                self.short_circuit(left, *operator, right, *span)
            }
            Expr::Binary { left, operator, right, span }
                if matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr)
                    && (root || chain) =>
            {
                let lowered = logical_as_if(left, *operator, right, *span);
                self.conditional_value(&lowered, root)
            }
            Expr::Binary { left, operator, right, span } => {
                let parts = self.in_order(&[(left, true), (right, true)], chain);
                let [left, right] = two(parts);
                Expr::Binary {
                    left: Box::new(left),
                    operator: *operator,
                    right: Box::new(right),
                    span: *span,
                }
            }
            Expr::Grouping { expression, span } => Expr::Grouping {
                expression: Box::new(self.expression(expression, false, chain)),
                span: *span,
            },
            _ => self.parts(expression),
        }
    }

    /// An expression that is not a conditional or a binary operator, with the
    /// conditional values among its operands hoisted.
    fn parts(&mut self, expression: &Expr) -> Expr {
        match expression {
            Expr::Unary { operator, expression, span } => Expr::Unary {
                operator: *operator,
                expression: Box::new(self.expression(expression, false, false)),
                span: *span,
            },
            Expr::Cast { expression, target, span } => Expr::Cast {
                expression: Box::new(self.expression(expression, false, false)),
                target: target.clone(),
                span: *span,
            },
            Expr::Borrow { expression, span } => Expr::Borrow {
                expression: Box::new(self.expression(expression, false, false)),
                span: *span,
            },
            Expr::BufferLiteral { length, span } => Expr::BufferLiteral {
                length: Box::new(self.expression(length, false, false)),
                span: *span,
            },
            Expr::FieldAccess { object, field, resolved_type, span } => Expr::FieldAccess {
                object: Box::new(self.expression(object, false, false)),
                field: field.clone(),
                resolved_type: resolved_type.clone(),
                span: *span,
            },
            Expr::Index { target, index, span } => {
                let parts = self.in_order(&[(target, false), (index, true)], false);
                let [target, index] = two(parts);
                Expr::Index { target: Box::new(target), index: Box::new(index), span: *span }
            }
            Expr::Call { .. }
            | Expr::MethodCall { .. }
            | Expr::Constructor { .. }
            | Expr::StructLit { .. } => self.calls(expression),
            _ => expression.clone(),
        }
    }

    /// A call, a method call or a struct literal: the operands are evaluated
    /// in source order.
    fn calls(&mut self, expression: &Expr) -> Expr {
        match expression {
            Expr::Call { callee, resolved_type, generic_arguments, arguments, span } => {
                Expr::Call {
                    callee: callee.clone(),
                    resolved_type: resolved_type.clone(),
                    generic_arguments: generic_arguments.clone(),
                    arguments: self.arguments(arguments),
                    span: *span,
                }
            }
            Expr::MethodCall { receiver, method, arguments, resolved_type, span } => {
                let receiver = self.expression(receiver, false, false);
                Expr::MethodCall {
                    receiver: Box::new(receiver),
                    method: method.clone(),
                    arguments: self.arguments(arguments),
                    resolved_type: resolved_type.clone(),
                    span: *span,
                }
            }
            Expr::Constructor { enum_type, variant, arguments, span } => Expr::Constructor {
                enum_type: enum_type.clone(),
                variant: variant.clone(),
                arguments: self.arguments(arguments),
                span: *span,
            },
            Expr::StructLit { name, type_arguments, resolved_type, fields, span } => {
                let values: Vec<(&Expr, bool)> =
                    fields.iter().map(|field| (&field.value, true)).collect();
                let values = self.in_order(&values, false);
                Expr::StructLit {
                    name: name.clone(),
                    type_arguments: type_arguments.clone(),
                    resolved_type: resolved_type.clone(),
                    fields: fields
                        .iter()
                        .zip(values)
                        .map(|(field, value)| StructFieldInit { value, ..field.clone() })
                        .collect(),
                    span: *span,
                }
            }
            _ => expression.clone(),
        }
    }

    /// The expressions of one evaluation, in source order. The second flag
    /// says whether the expression may be bound to a temporary when a later
    /// one is hoisted.
    fn in_order(&mut self, items: &[(&Expr, bool)], chain: bool) -> Vec<Expr> {
        self.in_order_rooted(items, chain, false)
    }

    /// As `in_order`, with the last expression the whole value of a statement
    /// when `root_last` holds.
    fn in_order_rooted(
        &mut self,
        items: &[(&Expr, bool)],
        chain: bool,
        root_last: bool,
    ) -> Vec<Expr> {
        let Some(last) = items.iter().rposition(|(expression, _)| needs_hoist(expression)) else {
            return items.iter().map(|(expression, _)| (*expression).clone()).collect();
        };
        let mut rewritten = Vec::with_capacity(items.len());
        for (index, (expression, bindable)) in items.iter().enumerate() {
            let root = root_last && index + 1 == items.len();
            let value = self.expression(expression, root, chain);
            let earlier = index < last && *bindable && is_effectful(&value);
            rewritten.push(if earlier { self.bind(value, "__nested_arg") } else { value });
        }
        rewritten
    }

    /// Expressions evaluated one after the other, such as the bounds of a
    /// loop: hoisting a later one binds the earlier ones first.
    pub(super) fn sequence(&mut self, expressions: &[&Expr]) -> Vec<Expr> {
        let items: Vec<(&Expr, bool)> =
            expressions.iter().map(|expression| (*expression, true)).collect();
        self.in_order(&items, true)
    }

    fn arguments(&mut self, arguments: &[Argument]) -> Vec<Argument> {
        let items: Vec<(&Expr, bool)> = arguments
            .iter()
            .map(|argument| (&argument.expression, argument_is_bindable(argument)))
            .collect();
        let values = self.in_order(&items, false);
        arguments
            .iter()
            .zip(values)
            .map(|(argument, expression)| Argument { expression, ..argument.clone() })
            .collect()
    }

    /// Binds `value` to a new temporary and returns the read of it.
    fn bind(&mut self, value: Expr, prefix: &str) -> Expr {
        let span = expression_span(&value);
        let name = format!("{prefix}_{}_{}", span.start, span.end);
        self.owners.push(Stmt::OwnerDecl {
            role: Role::Erg,
            name: name.clone(),
            ty: None,
            resolved_type: None,
            initializer: value,
            span,
        });
        Expr::Identifier { name, span }
    }

    /// `left && right` and `left || right` whose right operand holds a
    /// conditional value: a flag that starts as `left`, and an `if` statement
    /// that evaluates `right` only when `left` does not decide.
    fn short_circuit(
        &mut self,
        left: &Expr,
        operator: BinaryOp,
        right: &Expr,
        span: SourceSpan,
    ) -> Expr {
        let left = self.expression(left, false, true);
        let name = format!("__nested_bool_{}_{}", span.start, span.end);
        self.owners.push(Stmt::OwnerDecl {
            role: Role::Erg,
            name: name.clone(),
            ty: Some("Bool".to_owned()),
            resolved_type: None,
            initializer: left,
            span,
        });
        let flag = Expr::Identifier { name: name.clone(), span };
        let condition = match operator {
            BinaryOp::LogicalAnd => flag.clone(),
            _ => Expr::Unary {
                operator: UnaryOp::LogicalNot,
                expression: Box::new(flag.clone()),
                span,
            },
        };
        let assignment =
            Stmt::Assignment { target: Place::Binding { name, span }, value: right.clone(), span };
        self.owners.push(Stmt::If {
            condition,
            then_branch: super::nested::normalize_block(&Block {
                statements: vec![assignment],
                span,
            }),
            else_branch: None,
            span,
        });
        flag
    }

    /// A conditional: a `root` one stays, any other is bound first unless a
    /// select may compute it.
    fn conditional_value(&mut self, expression: &Expr, root: bool) -> Expr {
        if !root && selects_safely(expression) {
            return self.select_parts(expression);
        }
        let parts = self.conditional_parts(expression, !root || self.value_root);
        if root {
            return parts;
        }
        let prefix =
            if matches!(expression, Expr::Case { .. }) { "__nested_case" } else { "__nested_if" };
        self.bind(parts, prefix)
    }

    /// The tail of a value branch: a conditional that is the whole tail is
    /// bound even when a select may compute it, so that its merge is typed.
    pub(super) fn tail(&mut self, expression: &Expr) -> Expr {
        if !matches!(expression, Expr::If { .. } | Expr::Case { .. }) {
            return self.expression(expression, false, false);
        }
        let parts = self.conditional_parts(expression, true);
        let prefix =
            if matches!(expression, Expr::Case { .. }) { "__nested_case" } else { "__nested_if" };
        self.bind(parts, prefix)
    }

    /// A select-safe `if` whose condition holds a conditional of its own.
    fn select_parts(&mut self, expression: &Expr) -> Expr {
        let Expr::If { condition, then_branch, else_branch, span } = expression else {
            return expression.clone();
        };
        Expr::If {
            condition: Box::new(self.expression(condition, false, true)),
            then_branch: then_branch.clone(),
            else_branch: else_branch.clone(),
            span: *span,
        }
    }

    /// The conditional with its condition (or subject) hoisted. Its branches
    /// are hoisted inside when `value_branches` holds, as the value branches
    /// of a conditional that is bound.
    fn conditional_parts(&mut self, expression: &Expr, value_branches: bool) -> Expr {
        match expression {
            Expr::If { condition, then_branch, else_branch, span } => Expr::If {
                condition: Box::new(self.expression(condition, false, true)),
                then_branch: if value_branches {
                    normalize_value_block(then_branch)
                } else {
                    then_branch.clone()
                },
                else_branch: if value_branches {
                    else_branch.as_ref().map(normalize_value_if_branch)
                } else {
                    else_branch.clone()
                },
                span: *span,
            },
            Expr::Case { mode, subject, branches, span } => Expr::Case {
                mode: *mode,
                subject: Box::new(self.expression(subject, false, true)),
                branches: if value_branches {
                    normalize_case_branches(branches)
                } else {
                    branches.clone()
                },
                span: *span,
            },
            other => other.clone(),
        }
    }

    /// An assigned place and its value: the index expressions of the place
    /// are evaluated before the value, in order. A `root` value stays.
    pub(super) fn assignment(&mut self, target: &Place, value: &Expr, root: bool) -> (Place, Expr) {
        let mut indices = Vec::new();
        collect_indices(target, &mut indices);
        let mut items: Vec<(&Expr, bool)> = indices.iter().map(|index| (*index, true)).collect();
        items.push((value, true));
        let mut values = self.in_order_rooted(&items, true, root);
        let value = values.pop().expect("the assigned value");
        (replace_indices(target, &mut values.into_iter()), value)
    }
}
