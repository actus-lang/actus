//! Expressions that produce a fresh owned value (ADR-0129). Nobody else holds
//! such a value, so an `erg` or `dat` argument takes it without a binding: the
//! callee becomes its owner and the caller keeps nothing to release.
//! REQ-OWN-0039: the value moves into the callee, which releases it at its own exits.

use crate::ast::{Argument, Expr, ReturnAccess, Role};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;

use super::VerbSignature;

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
            Expr::Constructor { .. } => true,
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

    /// Whether a call of `signature` may observe the value of `expression`, which nothing holds:
    /// a fresh owned value, when the call gives nothing that can still observe it.
    /// REQ-OWN-0105
    pub(super) fn observes_fresh_value(
        &self,
        expression: &Expr,
        signature: &VerbSignature,
    ) -> bool {
        let gives_view = signature.return_access == Some(ReturnAccess::Abs)
            || signature.return_type_name.as_ref().is_some_and(|ty| self.type_holds_view(ty));
        !gives_view && self.yields_fresh_owner(expression)
    }

    /// Records that the values which the call at `span` observes and nothing holds end after it,
    /// the last one first.
    /// REQ-OWN-0105, REQ-CLEAN-0101
    pub(super) fn release_observed_values(
        &mut self,
        arguments: &[Argument],
        indices: &[usize],
        signature: &VerbSignature,
        span: SourceSpan,
    ) {
        for (argument, index) in arguments.iter().zip(indices).rev() {
            if signature.params[*index].1 == Role::Abs
                && argument.role == Some(Role::Abs)
                && self.observes_fresh_value(&argument.expression, signature)
            {
                self.release_observed(argument.expression.ungrouped(), span);
            }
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
            Expr::Call { callee, .. } => self.describe_call(expression, callee),
            Expr::StringLiteral { .. } => "string literal".to_owned(),
            Expr::BufferLiteral { .. } => "buffer literal".to_owned(),
            Expr::Binary { .. } | Expr::Unary { .. } | Expr::Cast { .. } => {
                "operator expression".to_owned()
            }
            _ => "expression".to_owned(),
        }
    }

    /// REQ-VIEW-0091, REQ-VIEW-0059: the result of `raw_slice` and of a verb or role method
    /// declared `-> abs` is named as the `abs` result it is.
    fn describe_call(&self, expression: &Expr, callee: &str) -> String {
        self.abs_view_result(expression).unwrap_or_else(|| format!("call to {callee}"))
    }
}
