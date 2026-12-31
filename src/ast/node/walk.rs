//! Every node of an owner, one at a time (ADR-0148, step M1).
//!
//! REQ-CG-0048: the count of the nodes by identity and the check of the facts
//! recorded about them both take the nodes from here, so the two cannot
//! disagree about what a node of an owner is.

use crate::ast::{
    Block, CaseBody, CaseBranch, Expr, ForBinding, IfBranch, NodeId, Owner, OwnerBody, Pattern,
    PatternBinding, Place, Stmt, VariantPayload,
};

/// A node that has an identity (REQ-CG-0048), in the form it is written in.
#[derive(Clone, Copy, Debug)]
pub enum Node<'a> {
    /// A block. A `loop` and a block statement are their block and are met as
    /// it, never as a statement.
    Block(&'a Block),
    /// A statement that has an identity of its own.
    Statement(&'a Stmt),
    /// The binding of a `for`.
    ForBinding(&'a ForBinding),
    /// A place that a statement writes to, and each place it is a part of.
    Place(&'a Place),
    /// An expression.
    Expression(&'a Expr),
    /// A branch of a `case`.
    Branch(&'a CaseBranch),
    /// The pattern of a branch.
    Pattern(&'a Pattern),
    /// A binding that a pattern makes.
    PatternBinding(&'a PatternBinding),
}

impl Node<'_> {
    /// REQ-CG-0048: the identity of the node inside its owner.
    pub fn id(self) -> NodeId {
        match self {
            Self::Block(block) => block.id,
            Self::Statement(statement) => statement.id(),
            Self::ForBinding(binding) => binding.id,
            Self::Place(place) => place.id(),
            Self::Expression(expression) => expression.id(),
            Self::Branch(branch) => branch.id,
            Self::Pattern(pattern) => pattern.id(),
            Self::PatternBinding(binding) => binding.id,
        }
    }
}

impl<'a> Owner<'a> {
    /// REQ-CG-0048: gives `visit` every node of the owner, each one once and
    /// before the nodes written inside it: the nodes of the body of a verb or
    /// a method, of the initializer of a constant, and of the default values
    /// of the fields of a pack.
    pub fn for_each_node(&self, visit: impl FnMut(Node<'a>)) {
        let mut walk = Walk { visit };
        match self.body {
            OwnerBody::Verb(verb) | OwnerBody::Method { method: verb, .. } => {
                walk.block(&verb.body);
            }
            OwnerBody::Constant(constant) => walk.expression(&constant.initializer),
            OwnerBody::Pack(pack) => {
                let defaults = pack.fields.iter().filter_map(|field| field.default_value.as_ref());
                defaults.for_each(|value| walk.expression(value));
            }
        }
    }
}

impl Block {
    /// REQ-CG-0048: [`Owner::for_each_node`] for the block and the nodes
    /// written inside it.
    pub(crate) fn for_each_node<'a>(&'a self, visit: impl FnMut(Node<'a>)) {
        Walk { visit }.block(self);
    }
}

impl Expr {
    /// REQ-CG-0048: [`Owner::for_each_node`] for the expression and the nodes
    /// written inside it.
    pub(crate) fn for_each_node<'a>(&'a self, visit: impl FnMut(Node<'a>)) {
        Walk { visit }.expression(self);
    }
}

/// Meets the nodes of a part of an owner in the order they are written.
struct Walk<F> {
    visit: F,
}

impl<'a, F: FnMut(Node<'a>)> Walk<F> {
    fn block(&mut self, block: &'a Block) {
        (self.visit)(Node::Block(block));
        block.statements.iter().for_each(|statement| self.statement(statement));
    }

    fn statement(&mut self, statement: &'a Stmt) {
        match statement {
            // A `loop` and a block statement are their block.
            Stmt::Loop(block) | Stmt::Block(block) => return self.block(block),
            _ => (self.visit)(Node::Statement(statement)),
        }
        match statement {
            Stmt::OwnerDecl { initializer: value, .. }
            | Stmt::Expression { expression: value, .. }
            | Stmt::Return { value, .. } => self.expression(value),
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.place(target);
                self.expression(value);
            }
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.conditional(condition, then_branch, else_branch.as_ref());
            }
            Stmt::ForRange { binding, start, end, body, .. } => {
                (self.visit)(Node::ForBinding(binding));
                self.expression(start);
                self.expression(end);
                self.block(body);
            }
            Stmt::ForArray { binding, collection, body, .. } => {
                (self.visit)(Node::ForBinding(binding));
                self.expression(collection);
                self.block(body);
            }
            Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Drop { .. }
            | Stmt::Loop(_)
            | Stmt::Block(_) => {}
        }
    }

    fn place(&mut self, place: &'a Place) {
        (self.visit)(Node::Place(place));
        match place {
            Place::Binding { .. } => {}
            Place::Field { object, .. } => self.place(object),
            Place::Index { target, index, .. } => {
                self.place(target);
                self.expression(index);
            }
        }
    }

    fn conditional(
        &mut self,
        condition: &'a Expr,
        then_branch: &'a Block,
        otherwise: Option<&'a IfBranch>,
    ) {
        self.expression(condition);
        self.block(then_branch);
        match otherwise {
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(nested)) => self.expression(nested),
            None => {}
        }
    }

    fn branch(&mut self, branch: &'a CaseBranch) {
        (self.visit)(Node::Branch(branch));
        self.pattern(&branch.pattern);
        branch.guard.iter().for_each(|guard| self.expression(guard));
        match &branch.body {
            CaseBody::Expression(value) => self.expression(value),
            CaseBody::Block(block) => self.block(block),
        }
    }

    fn pattern(&mut self, pattern: &'a Pattern) {
        (self.visit)(Node::Pattern(pattern));
        let Pattern::Variant { payload, .. } = pattern else { return };
        match payload {
            VariantPayload::Unit => {}
            VariantPayload::Positional(bindings) => {
                bindings.iter().for_each(|binding| (self.visit)(Node::PatternBinding(binding)));
            }
            VariantPayload::Named(fields) => {
                let bindings = fields.iter().map(|field| &field.binding);
                bindings.for_each(|binding| (self.visit)(Node::PatternBinding(binding)));
            }
        }
    }

    fn expression(&mut self, expression: &'a Expr) {
        (self.visit)(Node::Expression(expression));
        match expression {
            Expr::BufferLiteral { length: part, .. }
            | Expr::Grouping { expression: part, .. }
            | Expr::Unary { expression: part, .. }
            | Expr::Cast { expression: part, .. }
            | Expr::Borrow { expression: part, .. }
            | Expr::Try { expression: part, .. }
            | Expr::FieldAccess { object: part, .. } => self.expression(part),
            Expr::Binary { left, right, .. } | Expr::Index { target: left, index: right, .. } => {
                self.expression(left);
                self.expression(right);
            }
            Expr::DottedCall { target, arguments, .. } => {
                self.expression(target);
                arguments.iter().for_each(|argument| self.expression(&argument.expression));
            }
            Expr::Call { arguments, .. } | Expr::Constructor { arguments, .. } => {
                arguments.iter().for_each(|argument| self.expression(&argument.expression));
            }
            Expr::StructLit { fields, .. } => {
                fields.iter().for_each(|field| self.expression(&field.value));
            }
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.conditional(condition, then_branch, else_branch.as_ref());
            }
            Expr::Case { subject, branches, .. } => {
                self.expression(subject);
                branches.iter().for_each(|branch| self.branch(branch));
            }
            Expr::Identifier { .. }
            | Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => {}
        }
    }
}
