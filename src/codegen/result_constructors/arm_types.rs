//! The type of a conditional value, read from the arms that are written for it (REQ-TYPE-0015,
//! REQ-CG-0015).

use std::collections::BTreeMap;

use super::known_types::KnownTypes;
use crate::ast::{Block, CaseBody, Expr, IfBranch, Stmt, TypeName};

impl KnownTypes {
    /// The type of an `if` value or a `case` value: the type of the first arm value that
    /// settles it. An unsuffixed integer literal takes the type of the other arms, so it settles
    /// nothing. A name in an arm is what the pattern of the arm binds or the arm declares, before
    /// it is a binding around the conditional.
    pub(super) fn conditional_type(
        &self,
        expression: &Expr,
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        match expression {
            Expr::If { then_branch, else_branch, .. } => {
                self.if_type(then_branch, else_branch.as_ref(), locals)
            }
            Expr::Case { subject, branches, .. } => {
                let matched = self.expression_type(subject, locals);
                branches.iter().find_map(|branch| {
                    let mut locals = locals.clone();
                    self.bind_pattern(&branch.pattern, matched.as_ref(), &mut locals);
                    match &branch.body {
                        CaseBody::Expression(value) => self.arm_value_type(value, &locals),
                        CaseBody::Block(block) => self.block_type(block, locals),
                    }
                })
            }
            _ => None,
        }
    }

    fn if_type(
        &self,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        self.block_type(then_branch, locals.clone()).or_else(|| match else_branch? {
            IfBranch::Block(block) => self.block_type(block, locals.clone()),
            IfBranch::ElseIf(nested) => self.conditional_type(nested, locals),
        })
    }

    /// The type of the value that `block` ends with, where `locals` are the bindings around it.
    fn block_type(
        &self,
        block: &Block,
        mut locals: BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        let (tail, statements) = block.statements.split_last()?;
        for statement in statements {
            if let Stmt::OwnerDecl { name, resolved_type, initializer, .. } = statement {
                let declared = resolved_type.clone();
                match declared.or_else(|| self.expression_type(initializer, &locals)) {
                    Some(owner_type) => locals.insert(name.clone(), owner_type),
                    None => locals.remove(name),
                };
            }
        }
        match tail {
            Stmt::Expression { expression, .. } => self.arm_value_type(expression, &locals),
            Stmt::If { then_branch, else_branch, .. } => {
                self.if_type(then_branch, else_branch.as_ref(), &locals)
            }
            _ => None,
        }
    }

    fn arm_value_type(
        &self,
        value: &Expr,
        locals: &BTreeMap<String, TypeName>,
    ) -> Option<TypeName> {
        let settles = !matches!(value, Expr::Integer { suffix: None, .. });
        settles.then(|| self.expression_type(value, locals)).flatten()
    }
}
