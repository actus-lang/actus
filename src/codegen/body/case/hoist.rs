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
//! The branches of a bound conditional are lowered statement by statement, so
//! the analyzer rejects a conditional value inside one (`E1150`); this pass
//! never hoists inside a branch.

use crate::ast::{
    Argument, BinaryOp, Block, Expr, IfBranch, Place, Role, Stmt, StructFieldInit, UnaryOp,
};
use crate::codegen::select_safe::selects_safely;
use crate::lexer::SourceSpan;

/// Hoists the conditional values of one statement.
pub(super) struct Hoister {
    /// The bindings to declare before the statement, in evaluation order.
    pub(super) owners: Vec<Stmt>,
}

impl Hoister {
    pub(super) fn new() -> Self {
        Self { owners: Vec::new() }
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
            Expr::Call { .. } | Expr::MethodCall { .. } | Expr::StructLit { .. } => {
                self.calls(expression)
            }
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
        let parts = self.conditional_parts(expression);
        if root {
            return parts;
        }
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
    /// stay as they are: a conditional value inside one is rejected.
    fn conditional_parts(&mut self, expression: &Expr) -> Expr {
        match expression {
            Expr::If { condition, then_branch, else_branch, span } => Expr::If {
                condition: Box::new(self.expression(condition, false, true)),
                then_branch: then_branch.clone(),
                else_branch: else_branch.clone(),
                span: *span,
            },
            Expr::Case { mode, subject, branches, span } => Expr::Case {
                mode: *mode,
                subject: Box::new(self.expression(subject, false, true)),
                branches: branches.clone(),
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

fn two(parts: Vec<Expr>) -> [Expr; 2] {
    let mut parts = parts.into_iter();
    [parts.next().expect("two operands"), parts.next().expect("two operands")]
}

fn collect_indices<'a>(target: &'a Place, indices: &mut Vec<&'a Expr>) {
    match target {
        Place::Binding { .. } => {}
        Place::Field { object, .. } => collect_indices(object, indices),
        Place::Index { target, index, .. } => {
            collect_indices(target, indices);
            indices.push(index);
        }
    }
}

/// `target` with its index expressions replaced by `values`, in the order
/// `collect_indices` found them.
fn replace_indices(target: &Place, values: &mut impl Iterator<Item = Expr>) -> Place {
    match target {
        Place::Binding { .. } => target.clone(),
        Place::Field { object, field, span } => Place::Field {
            object: Box::new(replace_indices(object, values)),
            field: field.clone(),
            span: *span,
        },
        Place::Index { target, span, .. } => {
            let inner = replace_indices(target, values);
            let index = values.next().expect("one value per index");
            Place::Index { target: Box::new(inner), index: Box::new(index), span: *span }
        }
    }
}

/// Whether a conditional value that a select may not compute, or any `case`,
/// is evaluated as part of `expression`; a conditional inside a branch is
/// handled where the branch is.
pub(super) fn needs_hoist(expression: &Expr) -> bool {
    match expression {
        Expr::Case { .. } => true,
        Expr::If { condition, .. } => !selects_safely(expression) || needs_hoist(condition),
        Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
            needs_hoist(left) || needs_hoist(right)
        }
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::BufferLiteral { length: expression, .. }
        | Expr::FieldAccess { object: expression, .. } => needs_hoist(expression),
        Expr::Call { arguments, .. } => {
            arguments.iter().any(|argument| needs_hoist(&argument.expression))
        }
        Expr::MethodCall { receiver, arguments, .. } => {
            needs_hoist(receiver)
                || arguments.iter().any(|argument| needs_hoist(&argument.expression))
        }
        Expr::StructLit { fields, .. } => fields.iter().any(|field| needs_hoist(&field.value)),
        _ => false,
    }
}

/// Whether evaluating `expression` can have an effect, read a binding that a
/// branch writes or trap: everything but a literal, a binding read, a struct
/// literal or a borrow.
fn is_effectful(expression: &Expr) -> bool {
    matches!(
        expression,
        Expr::Call { .. }
            | Expr::MethodCall { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
            | Expr::Cast { .. }
            | Expr::Index { .. }
            | Expr::FieldAccess { .. }
            | Expr::If { .. }
            | Expr::Case { .. }
    )
}

/// An argument that may be bound to a temporary: a value, not a place that
/// the call borrows, lends or moves out of a binding.
fn argument_is_bindable(argument: &Argument) -> bool {
    match &argument.role {
        None => true,
        Some(Role::Erg | Role::Dat) => {
            matches!(argument.expression, Expr::Call { .. } | Expr::MethodCall { .. })
        }
        Some(Role::Abs | Role::Ins) => false,
    }
}

/// `left && right` as `if left { right } else { false }`, and `left || right`
/// as `if left { true } else { right }`.
fn logical_as_if(left: &Expr, operator: BinaryOp, right: &Expr, span: SourceSpan) -> Expr {
    let (then_value, else_value) = match operator {
        BinaryOp::LogicalAnd => (right.clone(), Expr::BoolLiteral { value: false, span }),
        _ => (Expr::BoolLiteral { value: true, span }, right.clone()),
    };
    let branch =
        |expression| Block { statements: vec![Stmt::Expression { expression, span }], span };
    Expr::If {
        condition: Box::new(left.clone()),
        then_branch: branch(then_value),
        else_branch: Some(IfBranch::Block(branch(else_value))),
        span,
    }
}

fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. }
        | Expr::Grouping { span, .. }
        | Expr::Unary { span, .. }
        | Expr::Cast { span, .. }
        | Expr::Binary { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Try { span, .. }
        | Expr::Call { span, .. }
        | Expr::MethodCall { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Case { span, .. }
        | Expr::If { span, .. } => *span,
    }
}
