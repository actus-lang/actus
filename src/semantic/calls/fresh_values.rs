//! Expressions that produce a fresh owned value (ADR-0129). Nobody else holds
//! such a value, so an `erg` or `dat` argument takes it without a binding: the
//! callee becomes its owner and the caller keeps nothing to release.
//! REQ-OWN-0039: the value moves into the callee, which releases it at its own exits.

use crate::ast::{Expr, ReturnAccess};

use crate::semantic::analyzer::Analyzer;

impl Analyzer {
    /// Whether `expression` produces a fresh owned value: a struct or pack
    /// literal, an enum constructor, an array constructor, a call whose
    /// declared result is owned, or a written `copy`. An `if` or `case` is not one,
    /// because code generation does not lower it in argument position. A view, a name and a field
    /// or element read out of an owner are not.
    /// REQ-OWN-0038: a fresh owned value is accepted as an `erg` or `dat` argument. REQ-OWN-0040:
    /// an `if` or `case` is not accepted yet. REQ-OWN-0041: a view, a name and a field or element
    /// read out of an owner are not fresh.
    pub(in crate::semantic) fn is_fresh_owned_value(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Grouping { expression, .. } => self.is_fresh_owned_value(expression),
            Expr::StructLit { .. } => true,
            Expr::FieldAccess { object, .. } => self.enum_receiver_name(object).is_some(),
            Expr::MethodCall { receiver, method, .. } => {
                self.enum_receiver_name(receiver).is_some() || self.signature_returns_owned(method)
            }
            Expr::Call { callee, arguments, .. } => {
                self.should_use_scalar_copy_intrinsic(callee, arguments)
                    || matches!(callee.as_str(), "Ok" | "Err")
                    || callee.split_once('[').is_some_and(|(head, _)| head == "Array")
                    || self
                        .call_signature_name(callee)
                        .is_some_and(|name| self.signature_returns_owned(&name))
            }
            _ => false,
        }
    }

    fn signature_returns_owned(&self, name: &str) -> bool {
        self.signatures
            .get(name)
            .is_some_and(|signature| signature.return_access == Some(ReturnAccess::Owned))
    }

    /// Names the construct that a `dat` argument rejects, so the message says
    /// what the argument is instead of calling it an expression (ADR-0129).
    /// REQ-DIAG-0005: the `E1010` message names the construct.
    pub(in crate::semantic) fn describe_rejected_dat_argument(&self, expression: &Expr) -> String {
        match expression {
            Expr::Grouping { expression, .. } => self.describe_rejected_dat_argument(expression),
            Expr::Borrow { .. } => "ref view".to_owned(),
            Expr::Index { .. } => "array element".to_owned(),
            Expr::Try { .. } => "? expression".to_owned(),
            Expr::If { .. } => "if expression".to_owned(),
            Expr::Case { .. } => "case expression".to_owned(),
            Expr::Call { callee, .. } => self.describe_call(callee),
            Expr::MethodCall { method, .. } => self.describe_call(method),
            Expr::StringLiteral { .. } => "string literal".to_owned(),
            Expr::BufferLiteral { .. } => "buffer literal".to_owned(),
            Expr::Binary { .. } | Expr::Unary { .. } | Expr::Cast { .. } => {
                "operator expression".to_owned()
            }
            _ => "expression".to_owned(),
        }
    }

    fn describe_call(&self, callee: &str) -> String {
        let view = self
            .call_signature_name(callee)
            .and_then(|name| self.signatures.get(&name))
            .is_some_and(|signature| signature.return_access == Some(ReturnAccess::Abs));
        if view { format!("abs result of {callee}") } else { format!("call to {callee}") }
    }
}
