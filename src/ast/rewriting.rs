//! Rewriting the expressions of a program where they stand.

use super::{Block, CaseBody, Expr, IfBranch, Place, Program, Stmt, TopLevelDecl};

/// A rewriting of the statements and the expressions of a program. The parts
/// of an expression are rewritten before the expression itself.
pub(crate) trait Rewriting {
    /// Rewrites `statement` before its expressions are rewritten.
    fn statement(&mut self, _statement: &mut Stmt) {}

    /// Rewrites `expression`, whose parts are rewritten.
    fn expression(&mut self, expression: &mut Expr);
}

impl Program {
    /// Applies `rewriting` to the body of every verb and of every method.
    pub(crate) fn rewrite(&mut self, rewriting: &mut dyn Rewriting) {
        for declaration in &mut self.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => verb.body.rewrite(rewriting),
                TopLevelDecl::Perform(perform) => {
                    for method in &mut perform.methods {
                        method.body.rewrite(rewriting);
                    }
                }
                _ => {}
            }
        }
    }
}

impl Block {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting) {
        for statement in &mut self.statements {
            rewriting.statement(statement);
            statement.rewrite_parts(rewriting);
        }
    }
}

impl Stmt {
    fn rewrite_parts(&mut self, rewriting: &mut dyn Rewriting) {
        match self {
            Self::OwnerDecl { initializer: value, .. }
            | Self::Expression { expression: value, .. }
            | Self::Return { value: Some(value), .. } => value.rewrite(rewriting),
            Self::Assignment { target, value, .. }
            | Self::CompoundAssignment { target, value, .. } => {
                target.rewrite(rewriting);
                value.rewrite(rewriting);
            }
            Self::If { condition, then_branch, else_branch, .. } => {
                condition.rewrite(rewriting);
                then_branch.rewrite(rewriting);
                else_branch.iter_mut().for_each(|branch| branch.rewrite(rewriting));
            }
            Self::Loop(block) | Self::Block(block) => block.rewrite(rewriting),
            Self::ForRange { start, end, body, .. } => {
                start.rewrite(rewriting);
                end.rewrite(rewriting);
                body.rewrite(rewriting);
            }
            Self::ForArray { collection, body, .. } => {
                collection.rewrite(rewriting);
                body.rewrite(rewriting);
            }
            Self::Return { value: None, .. }
            | Self::Break { .. }
            | Self::Continue { .. }
            | Self::Drop { .. } => {}
        }
    }
}

impl Place {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting) {
        match self {
            Self::Binding { .. } => {}
            Self::Field { object, .. } => object.rewrite(rewriting),
            Self::Index { target, index, .. } => {
                target.rewrite(rewriting);
                index.rewrite(rewriting);
            }
        }
    }
}

impl IfBranch {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting) {
        match self {
            Self::Block(block) => block.rewrite(rewriting),
            Self::ElseIf(nested) => nested.rewrite(rewriting),
        }
    }
}

impl Expr {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting) {
        match self {
            Self::BufferLiteral { length: part, .. }
            | Self::Grouping { expression: part, .. }
            | Self::Unary { expression: part, .. }
            | Self::Cast { expression: part, .. }
            | Self::Borrow { expression: part, .. }
            | Self::Try { expression: part, .. }
            | Self::FieldAccess { object: part, .. } => part.rewrite(rewriting),
            Self::Binary { left, right, .. } | Self::Index { target: left, index: right, .. } => {
                left.rewrite(rewriting);
                right.rewrite(rewriting);
            }
            Self::Call { arguments, .. }
            | Self::Constructor { arguments, .. }
            | Self::DottedCall { arguments, .. } => {
                arguments.iter_mut().for_each(|argument| argument.expression.rewrite(rewriting));
            }
            Self::StructLit { fields, .. } => {
                fields.iter_mut().for_each(|field| field.value.rewrite(rewriting));
            }
            Self::If { condition, then_branch, else_branch, .. } => {
                condition.rewrite(rewriting);
                then_branch.rewrite(rewriting);
                else_branch.iter_mut().for_each(|branch| branch.rewrite(rewriting));
            }
            Self::Case { subject, branches, .. } => {
                subject.rewrite(rewriting);
                for branch in branches {
                    branch.guard.iter_mut().for_each(|guard| guard.rewrite(rewriting));
                    match &mut branch.body {
                        CaseBody::Expression(value) => value.rewrite(rewriting),
                        CaseBody::Block(block) => block.rewrite(rewriting),
                    }
                }
            }
            Self::Identifier { .. }
            | Self::Integer { .. }
            | Self::BoolLiteral { .. }
            | Self::FloatLiteral { .. }
            | Self::StringLiteral { .. } => {}
        }
        rewriting.expression(self);
    }
}
