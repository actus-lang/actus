//! The error of the method spelling and the one form that its fix writes.

use crate::ast::{Expr, Role};
use crate::lexer::SourceSpan;

use super::super::errors::{DottedCallRewrite, SemanticError, SemanticErrorKind};
use super::bindings::BindingFact;
use super::receiver_target::ReceiverTarget;
use super::scan::Scan;

impl Scan<'_> {
    /// REQ-OWN-0079, REQ-DIAG-0013: `receiver.verb(...)` does not call a verb;
    /// the error carries the one form that the fix writes (`E1152`).
    pub(super) fn dotted_call_error(
        &self,
        receiver: &Expr,
        method: &str,
        span: SourceSpan,
    ) -> SemanticError {
        SemanticError {
            kind: SemanticErrorKind::DottedCallForm {
                method: method.to_owned(),
                rewrite: self.rewrite(receiver, method),
            },
            span,
        }
    }

    /// REQ-DIAG-0013: the one form of the call, and whether it keeps the meaning
    /// of the method spelling: the name means exactly one verb or method, and the
    /// role written is the role the compiler executed for the receiver.
    fn rewrite(&self, receiver: &Expr, method: &str) -> Option<DottedCallRewrite> {
        let target = self.receiver_target(method)?;
        let root = self.root_binding(receiver);
        let safe = target.candidates == 1 && self.executes_today(&target, receiver, root);
        Some(DottedCallRewrite {
            receiver_label: target.label.to_owned(),
            role: root.is_some().then_some(target.role),
            parameters: target.parameters,
            safe,
        })
    }

    /// REQ-OWN-0078, REQ-OWN-0080: whether the compiler already ran the call
    /// with the declared role for the receiver. A hand-over needs no role at
    /// the method spelling, so it is the same call; an exclusive loan needs an
    /// owner that can be lent; a read was inferred only for a view binding. A
    /// fresh value is no participant to write a role for, so it cannot be lent
    /// or read in the one form either. `root` is the binding that holds the
    /// receiver.
    fn executes_today(
        &self,
        target: &ReceiverTarget,
        receiver: &Expr,
        root: Option<&BindingFact>,
    ) -> bool {
        let root = root.filter(|binding| binding.declared);
        match target.role {
            Role::Dat | Role::Erg => true,
            Role::Ins => root.is_some_and(|binding| binding.role != Role::Abs),
            Role::Abs if target.label == "buffer" => root.is_some(),
            Role::Abs => self.is_view(receiver, root),
        }
    }

    /// Whether the receiver is a view that a read needs no role for: a binding
    /// declared `abs`, or an element or a borrow of a binding.
    fn is_view(&self, receiver: &Expr, root: Option<&BindingFact>) -> bool {
        match receiver {
            Expr::Identifier { .. } => root.is_some_and(|binding| binding.role == Role::Abs),
            Expr::Index { .. } => root.is_some(),
            Expr::Borrow { expression, .. } => self.root_binding(expression).is_some(),
            _ => false,
        }
    }

    /// The binding that holds the place the receiver names, through fields,
    /// elements and a borrow.
    fn root_binding(&self, expression: &Expr) -> Option<&BindingFact> {
        match expression {
            Expr::Identifier { name, .. } => self.scope.lookup(name),
            Expr::FieldAccess { object, .. } => self.root_binding(object),
            Expr::Index { target, .. } => self.root_binding(target),
            Expr::Borrow { expression, .. } => self.root_binding(expression),
            _ => None,
        }
    }
}
