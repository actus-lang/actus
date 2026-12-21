//! New identities for a copy of a part of a declaration (ADR-0148, step M1).
//!
//! REQ-CG-0048: a node keeps its identity for as long as it exists, and no two
//! nodes of one owner share one. A copy of an expression, a statement or a
//! block is made of new nodes: when it stands next to what it was copied from,
//! or in another owner (the value of a constant read in a verb), every node of
//! the copy takes a new identity from the owner that receives it.

use super::{
    Block, CaseBody, Expr, IfBranch, NodeId, NodeIds, Pattern, Place, Stmt, VariantPayload,
};

impl Expr {
    /// REQ-CG-0048: gives the expression and every node inside it a new
    /// identity of the owner of `ids`.
    pub(crate) fn renumber(&mut self, ids: &mut NodeIds) {
        *self.id_mut() = ids.fresh();
        match self {
            Self::BufferLiteral { length: part, .. }
            | Self::Grouping { expression: part, .. }
            | Self::Unary { expression: part, .. }
            | Self::Cast { expression: part, .. }
            | Self::Borrow { expression: part, .. }
            | Self::Try { expression: part, .. }
            | Self::FieldAccess { object: part, .. } => part.renumber(ids),
            Self::Binary { left, right, .. } | Self::Index { target: left, index: right, .. } => {
                left.renumber(ids);
                right.renumber(ids);
            }
            Self::DottedCall { target, arguments, .. } => {
                target.renumber(ids);
                arguments.iter_mut().for_each(|argument| argument.expression.renumber(ids));
            }
            Self::Call { arguments, .. } | Self::Constructor { arguments, .. } => {
                arguments.iter_mut().for_each(|argument| argument.expression.renumber(ids));
            }
            Self::StructLit { fields, .. } => {
                fields.iter_mut().for_each(|field| field.value.renumber(ids));
            }
            Self::If { condition, then_branch, else_branch, .. } => {
                renumber_conditional(condition, then_branch, else_branch.as_mut(), ids);
            }
            Self::Case { subject, branches, .. } => {
                subject.renumber(ids);
                for branch in branches {
                    branch.id = ids.fresh();
                    branch.pattern.renumber(ids);
                    branch.guard.iter_mut().for_each(|guard| guard.renumber(ids));
                    match &mut branch.body {
                        CaseBody::Expression(value) => value.renumber(ids),
                        CaseBody::Block(block) => block.renumber(ids),
                    }
                }
            }
            Self::Identifier { .. }
            | Self::Integer { .. }
            | Self::BoolLiteral { .. }
            | Self::FloatLiteral { .. }
            | Self::StringLiteral { .. } => {}
        }
    }

    fn id_mut(&mut self) -> &mut NodeId {
        match self {
            Self::Identifier { id, .. }
            | Self::Integer { id, .. }
            | Self::BoolLiteral { id, .. }
            | Self::BufferLiteral { id, .. }
            | Self::FloatLiteral { id, .. }
            | Self::StringLiteral { id, .. }
            | Self::Grouping { id, .. }
            | Self::Unary { id, .. }
            | Self::Binary { id, .. }
            | Self::Borrow { id, .. }
            | Self::Try { id, .. }
            | Self::Call { id, .. }
            | Self::DottedCall { id, .. }
            | Self::Constructor { id, .. }
            | Self::StructLit { id, .. }
            | Self::FieldAccess { id, .. }
            | Self::Index { id, .. }
            | Self::Case { id, .. }
            | Self::Cast { id, .. }
            | Self::If { id, .. } => id,
        }
    }
}

impl Block {
    /// REQ-CG-0048: gives the block and every node inside it a new identity of
    /// the owner of `ids`.
    pub(crate) fn renumber(&mut self, ids: &mut NodeIds) {
        self.id = ids.fresh();
        self.statements.iter_mut().for_each(|statement| statement.renumber(ids));
    }
}

impl Stmt {
    /// REQ-CG-0048: gives the statement and every node inside it a new
    /// identity of the owner of `ids`.
    pub(crate) fn renumber(&mut self, ids: &mut NodeIds) {
        match self {
            // A `loop` and a block statement are their block.
            Self::Loop(block) | Self::Block(block) => block.renumber(ids),
            Self::OwnerDecl { initializer: value, id, .. }
            | Self::Expression { expression: value, id, .. }
            | Self::Return { value: Some(value), id, .. } => {
                *id = ids.fresh();
                value.renumber(ids);
            }
            Self::Assignment { target, value, id, .. }
            | Self::CompoundAssignment { target, value, id, .. } => {
                *id = ids.fresh();
                target.renumber(ids);
                value.renumber(ids);
            }
            Self::If { condition, then_branch, else_branch, id, .. } => {
                *id = ids.fresh();
                renumber_conditional(condition, then_branch, else_branch.as_mut(), ids);
            }
            Self::ForRange { binding, start, end, body, id, .. } => {
                *id = ids.fresh();
                binding.id = ids.fresh();
                start.renumber(ids);
                end.renumber(ids);
                body.renumber(ids);
            }
            Self::ForArray { binding, collection, body, id, .. } => {
                *id = ids.fresh();
                binding.id = ids.fresh();
                collection.renumber(ids);
                body.renumber(ids);
            }
            Self::Return { value: None, id, .. }
            | Self::Break { id, .. }
            | Self::Continue { id, .. }
            | Self::Drop { id, .. } => *id = ids.fresh(),
        }
    }
}

impl Place {
    fn renumber(&mut self, ids: &mut NodeIds) {
        match self {
            Self::Binding { id, .. } => *id = ids.fresh(),
            Self::Field { object, id, .. } => {
                *id = ids.fresh();
                object.renumber(ids);
            }
            Self::Index { target, index, id, .. } => {
                *id = ids.fresh();
                target.renumber(ids);
                index.renumber(ids);
            }
        }
    }
}

impl Pattern {
    fn renumber(&mut self, ids: &mut NodeIds) {
        match self {
            Self::Literal { id, .. } | Self::Wildcard { id, .. } => *id = ids.fresh(),
            Self::Variant { payload, id, .. } => {
                *id = ids.fresh();
                match payload {
                    VariantPayload::Unit => {}
                    VariantPayload::Positional(bindings) => {
                        bindings.iter_mut().for_each(|binding| binding.id = ids.fresh());
                    }
                    VariantPayload::Named(fields) => {
                        fields.iter_mut().for_each(|field| field.binding.id = ids.fresh());
                    }
                }
            }
        }
    }
}

fn renumber_conditional(
    condition: &mut Expr,
    then_branch: &mut Block,
    otherwise: Option<&mut IfBranch>,
    ids: &mut NodeIds,
) {
    condition.renumber(ids);
    then_branch.renumber(ids);
    match otherwise {
        Some(IfBranch::Block(block)) => block.renumber(ids),
        Some(IfBranch::ElseIf(nested)) => nested.renumber(ids),
        None => {}
    }
}
