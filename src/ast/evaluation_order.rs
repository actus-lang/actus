//! The parts of an expression that are evaluated with it, and whether
//! evaluating them may leave the verb or the loop.

use super::{BinaryOp, Block, CaseBody, CaseBranch, Expr, IfBranch, Stmt};

impl Expr {
    /// The parts of the expression that are always evaluated, in the order
    /// they are evaluated. A part that runs on one path only, an arm of a
    /// conditional or the right operand of `&&` and `||`, is not one of them.
    pub fn evaluated_parts(&self) -> Vec<&Expr> {
        match self {
            Self::Call { arguments, .. } | Self::Constructor { arguments, .. } => {
                arguments.iter().map(|argument| &argument.expression).collect()
            }
            Self::StructLit { fields, .. } => fields.iter().map(|field| &field.value).collect(),
            Self::Binary { left, operator, .. } if operator.is_logical() => vec![left],
            Self::Binary { left, right, .. } => vec![left, right],
            Self::Index { target, index, .. } => vec![target, index],
            Self::If { condition: part, .. }
            | Self::Case { subject: part, .. }
            | Self::Grouping { expression: part, .. }
            | Self::Unary { expression: part, .. }
            | Self::Cast { expression: part, .. }
            | Self::Borrow { expression: part, .. }
            | Self::Try { expression: part, .. }
            | Self::BufferLiteral { length: part, .. }
            | Self::FieldAccess { object: part, .. } => vec![part],
            _ => Vec::new(),
        }
    }

    /// Whether the evaluation of the expression may leave the verb or the
    /// loop it stands in: an arm of a conditional value in it holds a
    /// `return`, a `break`, a `continue` or a `?`.
    pub fn may_leave(&self) -> bool {
        match self {
            Self::Try { .. } => true,
            Self::If { condition, then_branch, else_branch, .. } => {
                condition.may_leave()
                    || then_branch.may_leave()
                    || else_branch.as_ref().is_some_and(branch_may_leave)
            }
            Self::Case { subject, branches, .. } => {
                subject.may_leave() || branches.iter().any(CaseBranch::may_leave)
            }
            Self::Binary { left, right, .. } => left.may_leave() || right.may_leave(),
            _ => self.evaluated_parts().into_iter().any(Expr::may_leave),
        }
    }
}

impl BinaryOp {
    /// `&&` and `||`, which evaluate their right operand only when the left
    /// one does not decide.
    pub const fn is_logical(self) -> bool {
        matches!(self, Self::LogicalAnd | Self::LogicalOr)
    }
}

impl CaseBranch {
    fn may_leave(&self) -> bool {
        match &self.body {
            CaseBody::Expression(value) => value.may_leave(),
            CaseBody::Block(block) => block.may_leave(),
        }
    }
}

impl Block {
    /// Whether the statements of the block may leave the verb or the loop
    /// that the block stands in.
    pub fn may_leave(&self) -> bool {
        self.statements.iter().any(|statement| statement_leaves(statement, false))
    }
}

fn branch_may_leave(branch: &IfBranch) -> bool {
    match branch {
        IfBranch::Block(block) => block.may_leave(),
        IfBranch::ElseIf(nested) => nested.may_leave(),
    }
}

/// Whether `statement` may leave; a `break` or a `continue` inside a loop of
/// the block (`in_loop`) stays in the block.
fn statement_leaves(statement: &Stmt, in_loop: bool) -> bool {
    let block = |block: &Block, in_loop: bool| {
        block.statements.iter().any(|statement| statement_leaves(statement, in_loop))
    };
    match statement {
        Stmt::Return { .. } => true,
        Stmt::Break { .. } | Stmt::Continue { .. } => !in_loop,
        Stmt::OwnerDecl { initializer: value, .. }
        | Stmt::Assignment { value, .. }
        | Stmt::CompoundAssignment { value, .. }
        | Stmt::Expression { expression: value, .. } => value.may_leave(),
        Stmt::If { condition, then_branch, else_branch, .. } => {
            condition.may_leave()
                || block(then_branch, in_loop)
                || match else_branch {
                    Some(IfBranch::Block(branch)) => block(branch, in_loop),
                    Some(IfBranch::ElseIf(nested)) => nested.may_leave(),
                    None => false,
                }
        }
        Stmt::Block(nested) => block(nested, in_loop),
        Stmt::Loop(nested) => block(nested, true),
        Stmt::ForRange { start, end, body, .. } => {
            start.may_leave() || end.may_leave() || block(body, true)
        }
        Stmt::ForArray { collection, body, .. } => collection.may_leave() || block(body, true),
        Stmt::Drop { .. } => false,
    }
}
