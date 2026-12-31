//! Rewriting the expressions of a program where they stand.

use super::{Block, CaseBody, Expr, IfBranch, NodeIds, Place, Program, Stmt, TopLevelDecl};

/// A rewriting of the statements and the expressions of a program. The parts
/// of an expression are rewritten before the expression itself.
///
/// REQ-CG-0048: each callback receives the identities of the verb or the
/// method that owns the node, `ids`. A node that the rewriting only changes
/// keeps its identity, and a node that it adds takes a new one from `ids`.
pub(crate) trait Rewriting {
    /// Rewrites `statement` before its expressions are rewritten.
    fn statement(&mut self, _statement: &mut Stmt, _ids: &mut NodeIds) {}

    /// Rewrites `expression`, whose parts are rewritten.
    fn expression(&mut self, expression: &mut Expr, ids: &mut NodeIds);
}

impl Program {
    /// Applies `rewriting` to the body of every verb and of every method,
    /// with the identities of that verb or method (REQ-CG-0048).
    pub(crate) fn rewrite(&mut self, rewriting: &mut dyn Rewriting) {
        for declaration in &mut self.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => verb.body.rewrite(rewriting, &mut verb.node_ids),
                TopLevelDecl::Perform(perform) => {
                    for method in &mut perform.methods {
                        method.body.rewrite(rewriting, &mut method.node_ids);
                    }
                }
                _ => {}
            }
        }
    }
}

impl super::VerbDecl {
    /// Applies `rewriting` to the body of the verb or the method, with its identities
    /// (REQ-CG-0048).
    pub(crate) fn rewrite_body(&mut self, rewriting: &mut dyn Rewriting) {
        self.body.rewrite(rewriting, &mut self.node_ids);
    }
}

impl Block {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting, ids: &mut NodeIds) {
        for statement in &mut self.statements {
            rewriting.statement(statement, ids);
            statement.rewrite_parts(rewriting, ids);
        }
    }
}

impl Stmt {
    fn rewrite_parts(&mut self, rewriting: &mut dyn Rewriting, ids: &mut NodeIds) {
        match self {
            Self::OwnerDecl { initializer: value, .. }
            | Self::Expression { expression: value, .. }
            | Self::Return { value, .. } => value.rewrite(rewriting, ids),
            Self::Assignment { target, value, .. }
            | Self::CompoundAssignment { target, value, .. } => {
                target.rewrite(rewriting, ids);
                value.rewrite(rewriting, ids);
            }
            Self::If { condition, then_branch, else_branch, .. } => {
                condition.rewrite(rewriting, ids);
                then_branch.rewrite(rewriting, ids);
                else_branch.iter_mut().for_each(|branch| branch.rewrite(rewriting, ids));
            }
            Self::Loop(block) | Self::Block(block) => block.rewrite(rewriting, ids),
            Self::ForRange { start, end, body, .. } => {
                start.rewrite(rewriting, ids);
                end.rewrite(rewriting, ids);
                body.rewrite(rewriting, ids);
            }
            Self::ForArray { collection, body, .. } => {
                collection.rewrite(rewriting, ids);
                body.rewrite(rewriting, ids);
            }
            Self::Break { .. } | Self::Continue { .. } | Self::Drop { .. } => {}
        }
    }
}

impl Place {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting, ids: &mut NodeIds) {
        match self {
            Self::Binding { .. } => {}
            Self::Field { object, .. } => object.rewrite(rewriting, ids),
            Self::Index { target, index, .. } => {
                target.rewrite(rewriting, ids);
                index.rewrite(rewriting, ids);
            }
        }
    }
}

impl IfBranch {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting, ids: &mut NodeIds) {
        match self {
            Self::Block(block) => block.rewrite(rewriting, ids),
            Self::ElseIf(nested) => nested.rewrite(rewriting, ids),
        }
    }
}

impl Expr {
    fn rewrite(&mut self, rewriting: &mut dyn Rewriting, ids: &mut NodeIds) {
        match self {
            Self::BufferLiteral { length: part, .. }
            | Self::Grouping { expression: part, .. }
            | Self::Unary { expression: part, .. }
            | Self::Cast { expression: part, .. }
            | Self::Borrow { expression: part, .. }
            | Self::Try { expression: part, .. }
            | Self::FieldAccess { object: part, .. } => part.rewrite(rewriting, ids),
            Self::Binary { left, right, .. } | Self::Index { target: left, index: right, .. } => {
                left.rewrite(rewriting, ids);
                right.rewrite(rewriting, ids);
            }
            Self::Call { arguments, .. }
            | Self::Constructor { arguments, .. }
            | Self::DottedCall { arguments, .. } => {
                arguments
                    .iter_mut()
                    .for_each(|argument| argument.expression.rewrite(rewriting, ids));
            }
            Self::StructLit { fields, .. } => {
                fields.iter_mut().for_each(|field| field.value.rewrite(rewriting, ids));
            }
            Self::If { condition, then_branch, else_branch, .. } => {
                condition.rewrite(rewriting, ids);
                then_branch.rewrite(rewriting, ids);
                else_branch.iter_mut().for_each(|branch| branch.rewrite(rewriting, ids));
            }
            Self::Case { subject, branches, .. } => {
                subject.rewrite(rewriting, ids);
                for branch in branches {
                    branch.guard.iter_mut().for_each(|guard| guard.rewrite(rewriting, ids));
                    match &mut branch.body {
                        CaseBody::Expression(value) => value.rewrite(rewriting, ids),
                        CaseBody::Block(block) => block.rewrite(rewriting, ids),
                    }
                }
            }
            Self::Identifier { .. }
            | Self::Integer { .. }
            | Self::BoolLiteral { .. }
            | Self::FloatLiteral { .. }
            | Self::StringLiteral { .. } => {}
        }
        rewriting.expression(self, ids);
    }
}
