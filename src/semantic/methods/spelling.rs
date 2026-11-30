//! The method spelling `receiver.verb(...)`, which does not call a verb
//! (ADR-0134): the error and the one form that the fix writes in its place.

use crate::ast::{Argument, BuiltinType, Expr, Role};
use crate::lexer::SourceSpan;

use super::super::analyzer::{Analyzer, canonical_type_name};
use super::super::errors::{MethodCallRewrite, SemanticError, SemanticErrorKind};

/// The parameter the receiver is, the role the signature declares for it, the
/// names of the parameters after it, and how many verbs or methods the call
/// could name.
struct ReceiverTarget {
    label: &'static str,
    role: Role,
    parameters: Vec<String>,
    candidates: usize,
}

impl Analyzer {
    /// REQ-OWN-0079, REQ-DIAG-0013: `receiver.verb(...)` does not call a verb;
    /// the error carries the one form that the fix writes (`E1152`). A receiver
    /// that holds a method spelling itself is analysed first, so the call that
    /// is reported is the innermost one and its receiver has a type.
    pub(super) fn method_spelling_error(
        &mut self,
        receiver: &Expr,
        method: &str,
        span: SourceSpan,
    ) -> SemanticError {
        if holds_method_call(receiver)
            && let Err(error) = self.visit_consumed_expression(receiver)
        {
            return error;
        }
        let rewrite = self.method_call_rewrite(receiver, method);
        SemanticError {
            kind: SemanticErrorKind::MethodCallForm { method: method.to_owned(), rewrite },
            span,
        }
    }

    /// REQ-DIAG-0013: the one form of the call, and whether it keeps the meaning
    /// of the method spelling: the call names exactly one verb or method, and the
    /// role written is the role the compiler executed for the receiver.
    fn method_call_rewrite(&self, receiver: &Expr, method: &str) -> Option<MethodCallRewrite> {
        let target = self.receiver_target(receiver, method)?;
        let place = self.root_binding_index(receiver).is_some();
        let safe = target.candidates == 1 && self.executes_today(&target, receiver, place);
        Some(MethodCallRewrite {
            receiver_label: target.label.to_owned(),
            role: place.then_some(target.role),
            parameters: target.parameters,
            safe,
        })
    }

    /// REQ-OWN-0078, REQ-OWN-0080: whether the compiler already ran the call
    /// with the declared role for the receiver. A hand-over needs no role at
    /// the method spelling, so it is the same call; an exclusive loan needs an
    /// owner that can be lent; a read was inferred only for a view binding. A
    /// fresh value is no participant to write a role for, so it cannot be lent
    /// or read in the one form either.
    fn executes_today(&self, target: &ReceiverTarget, receiver: &Expr, place: bool) -> bool {
        match target.role {
            Role::Dat | Role::Erg => true,
            Role::Ins => place && self.is_exclusive_owner(receiver),
            Role::Abs if target.label == "buffer" => place && self.is_readable_owner(receiver),
            Role::Abs => self.is_borrow_argument(receiver),
        }
    }

    fn receiver_target(&self, receiver: &Expr, method: &str) -> Option<ReceiverTarget> {
        if let Some(role) = self.dynamic_role_for_expression(receiver) {
            return self.role_method_target(&role, method, 1);
        }
        if let Some(role) = self.generic_role_for_expression(receiver) {
            let count = self.receiver_candidate_count(method, receiver)?;
            return self.role_method_target(&role, method, count);
        }
        if method == "place" && self.arena_provenance(receiver).is_some() {
            return Some(intrinsic_target("arena", Role::Ins, &["value"]));
        }
        if method == "raw_slice" && self.expression_type(receiver) == Some(BuiltinType::Buffer) {
            return Some(intrinsic_target("buffer", Role::Abs, &["start", "length"]));
        }
        self.static_target(receiver, method)
    }

    fn role_method_target(
        &self,
        role: &str,
        method: &str,
        candidates: usize,
    ) -> Option<ReceiverTarget> {
        let declaration =
            self.role_types.get(role)?.methods.iter().find(|candidate| candidate.name == method)?;
        let (receiver, rest) = declaration.params.split_first()?;
        Some(ReceiverTarget {
            label: "self",
            role: receiver.role.clone(),
            parameters: rest.iter().map(|parameter| parameter.name.clone()).collect(),
            candidates,
        })
    }

    /// The verb, or the method of a `perform`, that takes the type of the
    /// receiver; the performed method wins, as it did at the method spelling.
    fn static_target(&self, receiver: &Expr, method: &str) -> Option<ReceiverTarget> {
        let type_name = self.resolved_type_name(receiver)?;
        let actual = canonical_type_name(&type_name);
        let signature = self
            .performance_signature(&actual, method)
            .or_else(|| self.signatures.get(method).cloned())?;
        let (name, role, _) = signature.params.first()?;
        if name != "self" {
            return None;
        }
        Some(ReceiverTarget {
            label: "self",
            role: role.clone(),
            parameters: signature.params[1..].iter().map(|(name, _, _)| name.clone()).collect(),
            candidates: self.receiver_candidate_count(method, receiver)?,
        })
    }
}

fn intrinsic_target(label: &'static str, role: Role, parameters: &[&str]) -> ReceiverTarget {
    ReceiverTarget {
        label,
        role,
        parameters: parameters.iter().map(|name| (*name).to_owned()).collect(),
        candidates: 1,
    }
}

/// Whether the expression holds a call written with a dot, in the receiver
/// position or as an operand, that is not looked at again by its own analysis.
fn holds_method_call(expression: &Expr) -> bool {
    match expression {
        Expr::MethodCall { .. } => true,
        Expr::Constructor { arguments, .. } => !arguments.is_empty(),
        Expr::Grouping { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::Try { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. } => holds_method_call(expression),
        Expr::FieldAccess { object, .. } => holds_method_call(object),
        Expr::Index { target, index, .. } => holds_method_call(target) || holds_method_call(index),
        Expr::Call { arguments, .. } => arguments.iter().any(holds_method_call_argument),
        Expr::Binary { left, right, .. } => holds_method_call(left) || holds_method_call(right),
        _ => false,
    }
}

fn holds_method_call_argument(argument: &Argument) -> bool {
    holds_method_call(&argument.expression)
}
