//! The count of the nodes of a program by identity (ADR-0148, step M1).

use std::collections::BTreeMap;

use super::{
    Block, CaseBody, Expr, IfBranch, NodeId, NodeIds, Pattern, Place, Program, Stmt, TopLevelDecl,
    VariantPayload,
};

/// A node whose identity breaks REQ-CG-0048.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NodeIdentityFault {
    /// The verb, the method (`role for Type::name`), the constant or the pack
    /// that owns the node.
    pub owner: String,
    pub id: NodeId,
    pub kind: NodeIdentityFaultKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeIdentityFaultKind {
    /// The owner never gave this identity.
    NotGiven,
    /// This many nodes of the owner have the identity.
    Shared(usize),
}

impl Program {
    /// REQ-CG-0048: the nodes whose identity the owner did not give, and the
    /// identities that more than one node of an owner has. A program that
    /// keeps the rule has none.
    pub fn node_identity_faults(&self) -> Vec<NodeIdentityFault> {
        let mut faults = Vec::new();
        for declaration in &self.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    let mut census = Census::default();
                    census.block(&verb.body);
                    census.report(&verb.name, &verb.node_ids, &mut faults);
                }
                TopLevelDecl::Perform(perform) => {
                    for method in &perform.methods {
                        let mut census = Census::default();
                        census.block(&method.body);
                        let owner = format!(
                            "{} for {}::{}",
                            perform.role_name, perform.target, method.name
                        );
                        census.report(&owner, &method.node_ids, &mut faults);
                    }
                }
                TopLevelDecl::Constant(constant) => {
                    let mut census = Census::default();
                    census.expression(&constant.initializer);
                    census.report(&constant.name, &constant.node_ids, &mut faults);
                }
                TopLevelDecl::Pack(pack) => {
                    let mut census = Census::default();
                    let defaults =
                        pack.fields.iter().filter_map(|field| field.default_value.as_ref());
                    defaults.for_each(|value| census.expression(value));
                    census.report(&pack.name, &pack.node_ids, &mut faults);
                }
                _ => {}
            }
        }
        faults
    }

    /// REQ-CG-0048: in a build with debug assertions, stops the compiler when
    /// a node of the program, as it is `phase`, has an identity that its owner
    /// did not give or that another node of the owner has.
    pub(crate) fn assert_node_identities(&self, phase: &str) {
        debug_assert!(
            self.node_identity_faults().is_empty(),
            "REQ-CG-0048 does not hold {phase}: {:?}",
            self.node_identity_faults()
        );
    }
}

impl Block {
    /// REQ-CG-0048: [`Program::node_identity_faults`] for the nodes of one
    /// block of `owner`, counted against the identities `given`.
    pub(crate) fn node_identity_faults(
        &self,
        owner: &str,
        given: &NodeIds,
    ) -> Vec<NodeIdentityFault> {
        let mut faults = Vec::new();
        let mut census = Census::default();
        census.block(self);
        census.report(owner, given, &mut faults);
        faults
    }
}

/// How many nodes of one owner have each identity.
#[derive(Default)]
struct Census {
    nodes: BTreeMap<NodeId, usize>,
}

impl Census {
    fn node(&mut self, id: NodeId) {
        *self.nodes.entry(id).or_default() += 1;
    }

    fn report(self, owner: &str, given: &NodeIds, faults: &mut Vec<NodeIdentityFault>) {
        for (id, nodes) in self.nodes {
            let kind = if id.index() >= given.count() {
                NodeIdentityFaultKind::NotGiven
            } else if nodes > 1 {
                NodeIdentityFaultKind::Shared(nodes)
            } else {
                continue;
            };
            faults.push(NodeIdentityFault { owner: owner.to_owned(), id, kind });
        }
    }

    fn block(&mut self, block: &Block) {
        self.node(block.id);
        block.statements.iter().for_each(|statement| self.statement(statement));
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            // A `loop` and a block statement are their block.
            Stmt::Loop(block) | Stmt::Block(block) => return self.block(block),
            _ => self.node(statement.id()),
        }
        match statement {
            Stmt::OwnerDecl { initializer: value, .. }
            | Stmt::Expression { expression: value, .. }
            | Stmt::Return { value: Some(value), .. } => self.expression(value),
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.place(target);
                self.expression(value);
            }
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.conditional(condition, then_branch, else_branch.as_ref());
            }
            Stmt::ForRange { binding, start, end, body, .. } => {
                self.node(binding.id);
                self.expression(start);
                self.expression(end);
                self.block(body);
            }
            Stmt::ForArray { binding, collection, body, .. } => {
                self.node(binding.id);
                self.expression(collection);
                self.block(body);
            }
            Stmt::Return { value: None, .. }
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Drop { .. }
            | Stmt::Loop(_)
            | Stmt::Block(_) => {}
        }
    }

    fn place(&mut self, place: &Place) {
        self.node(place.id());
        match place {
            Place::Binding { .. } => {}
            Place::Field { object, .. } => self.place(object),
            Place::Index { target, index, .. } => {
                self.place(target);
                self.expression(index);
            }
        }
    }

    fn conditional(&mut self, condition: &Expr, then_branch: &Block, otherwise: Option<&IfBranch>) {
        self.expression(condition);
        self.block(then_branch);
        match otherwise {
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(nested)) => self.expression(nested),
            None => {}
        }
    }

    fn pattern(&mut self, pattern: &Pattern) {
        self.node(pattern.id());
        let Pattern::Variant { payload, .. } = pattern else { return };
        match payload {
            VariantPayload::Unit => {}
            VariantPayload::Positional(bindings) => {
                bindings.iter().for_each(|binding| self.node(binding.id));
            }
            VariantPayload::Named(fields) => {
                fields.iter().for_each(|field| self.node(field.binding.id));
            }
        }
    }

    fn expression(&mut self, expression: &Expr) {
        self.node(expression.id());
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
                for branch in branches {
                    self.node(branch.id);
                    self.pattern(&branch.pattern);
                    branch.guard.iter().for_each(|guard| self.expression(guard));
                    match &branch.body {
                        CaseBody::Expression(value) => self.expression(value),
                        CaseBody::Block(block) => self.block(block),
                    }
                }
            }
            Expr::Identifier { .. }
            | Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => {}
        }
    }
}
