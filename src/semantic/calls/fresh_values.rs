//! Expressions that produce a fresh owned value (ADR-0129). Nobody else holds
//! such a value, so an `erg` or `dat` argument takes it without a binding: the
//! callee becomes its owner and the caller keeps nothing to release.
//! REQ-OWN-0039: the value moves into the callee, which releases it at its own exits.

use crate::ast::{Argument, Expr, ReturnAccess, Role};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::SemanticError;
use crate::semantic::resolutions::Callee;

use super::VerbSignature;
use super::arguments::unfit_role;

impl Analyzer {
    /// Whether `expression`, which the analysis has judged, produces a fresh owned value: a struct
    /// or pack literal, an enum constructor, an array constructor, a buffer literal, a call of a
    /// verb or a role method whose declared result is owned, or a written `copy`. An `if` or `case` is not one,
    /// because code generation does not lower it in argument position. A view, a name and a field
    /// or element read out of an owner are not.
    /// REQ-OWN-0038: a fresh owned value is accepted as an `erg` or `dat` argument. REQ-OWN-0040:
    /// an `if` or `case` is not accepted yet. REQ-OWN-0041: a view, a name and a field or element
    /// read out of an owner are not fresh.
    pub(in crate::semantic) fn is_fresh_owned_value(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Grouping { expression, .. } => self.is_fresh_owned_value(expression),
            Expr::StructLit { .. } | Expr::Constructor { .. } | Expr::BufferLiteral { .. } => true,
            Expr::Call { id, .. } => match self.resolved_call(*id).map(|call| &call.callee) {
                Some(Callee::Language(action)) => action.makes_owned_value(),
                _ => self.call_signature(*id).is_some_and(|signature| signature.returns_owned()),
            },
            _ => false,
        }
    }

    /// Whether nobody holds the value of `expression`: it is a fresh owned value, or a field of a
    /// value that nothing holds (ADR-0125).
    pub(in crate::semantic) fn belongs_to_nobody(&self, expression: &Expr) -> bool {
        self.is_fresh_owned_value(expression) || Self::reads_temporary(expression)
    }

    /// Whether `expression` is the read of a binding that the analysis made for a value that belongs
    /// to nobody else. The statement makes the value, so its argument is judged like the value. A
    /// step that observes what a conditional chooses hands nothing over.
    /// REQ-OWN-0138
    pub(super) fn reads_step_of_fresh_value(&self, expression: &Expr) -> bool {
        matches!(expression, Expr::Identifier { .. })
            && !self.is_observed(expression)
            && self.is_in_step_of_fresh_value(expression)
    }

    /// Whether the place `expression` lies in a value that belongs to nobody else and that the
    /// analysis bound because a later part of the statement can leave.
    pub(in crate::semantic) fn is_in_step_of_fresh_value(&self, expression: &Expr) -> bool {
        self.root_binding_index(expression)
            .is_some_and(|root| self.steps_of_fresh_values.contains(&root))
    }

    /// Rejects the view that `callee` gives of the place `expression` in a value that the program
    /// gives no owner: the value ends with the statement, before the view of it. The step that
    /// holds the value while a later part can leave changes nothing about that.
    /// REQ-OWN-0105, REQ-OWN-0138
    pub(in crate::semantic) fn ensure_outlived(
        &self,
        callee: &str,
        parameter: &str,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if self.is_in_step_of_fresh_value(expression) {
            return Err(unfit_role(callee, parameter, expression));
        }
        Ok(())
    }

    /// Whether a call of `signature` gives a view, or a value that holds one.
    pub(super) fn gives_view(&self, signature: &VerbSignature) -> bool {
        signature.return_access == Some(ReturnAccess::Abs)
            || signature.return_type_name.as_ref().is_some_and(|ty| self.type_holds_view(ty))
    }

    /// Whether a call of `signature` may observe the value of `expression`, which nothing holds:
    /// a fresh owned value, when the call gives nothing that can still observe it.
    /// REQ-OWN-0105
    pub(super) fn observes_fresh_value(
        &self,
        expression: &Expr,
        signature: &VerbSignature,
    ) -> bool {
        !self.gives_view(signature) && self.yields_fresh_owner(expression)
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
