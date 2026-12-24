use crate::ast::{Expr, Stmt};
use crate::lexer::SourceSpan;

use super::VerbSignature;
use super::analyzer::{Analyzer, expression_span};
use super::dispatch::{is_console_name, print_uses_label};
use super::errors::{SemanticError, SemanticErrorKind};
use super::signatures;

/// REQ-OWN-0106: whether a call of `signature` hands nothing to the place it stands in: the
/// signature declares no result, or `Void`.
fn returns_nothing(signature: &VerbSignature) -> bool {
    !crate::ast::returns_value(signature.return_type_name.as_ref())
}

impl Analyzer {
    /// Whether a call of `signature` is no value for the place that it stands in. REQ-CG-0057: a
    /// verb that is an instance was held to the rule as it is written; where it gives `Void` to a
    /// type parameter, a call whose result has that type hands over a participant without bytes.
    fn hands_nothing_over(&self, signature: &VerbSignature) -> bool {
        returns_nothing(signature) && !self.instance_gives_void
    }

    /// Rejects a call to a verb that returns nothing unless its value is dropped
    /// by a statement (E1141).
    pub(in crate::semantic) fn reject_void_call_value(
        &self,
        callee: &str,
        signature: &VerbSignature,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.hands_nothing_over(signature) && !self.call_value_dropped {
            return Err(SemanticError {
                kind: SemanticErrorKind::VoidValue { callee: callee.to_owned() },
                span,
            });
        }
        Ok(())
    }

    /// Rejects a console call (`print`, `eprint`, `println` or `eprintln`) whose value is used. Both write text
    /// and return nothing, exactly like a user verb without a result type, so
    /// the call is only valid as a statement of its own (E1141).
    pub(in crate::semantic) fn reject_output_call_value(
        &self,
        callee: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.call_value_dropped {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::VoidValue { callee: callee.to_owned() },
            span,
        })
    }

    /// Whether a call of `print` or `eprint` resolves to the built-in output
    /// intrinsic, which returns nothing, rather than to a user verb of that
    /// name.
    fn is_output_intrinsic_call(&self, callee: &str, arguments: &[crate::ast::Argument]) -> bool {
        if crate::ast::is_flush_call(callee, arguments) {
            return true;
        }
        if !is_console_name(callee) {
            return false;
        }
        match self.signatures.get(callee) {
            None => true,
            Some(_) => {
                print_uses_label(arguments)
                    && !signatures::has_matching_named_signature(
                        self.signatures.get(callee),
                        arguments,
                    )
            }
        }
    }

    /// The span and verb name of an expression that is a direct call to a verb
    /// returning nothing, once the call has been resolved by its name.
    fn void_call(&self, expression: &Expr) -> Option<(SourceSpan, String)> {
        let Expr::Call { callee: name, arguments, .. } = expression else {
            return None;
        };
        if self.is_output_intrinsic_call(name, arguments) {
            return Some((expression_span(expression), name.clone()));
        }
        let signature = self
            .call_signature_name(name)
            .and_then(|lookup| self.signatures.get(&lookup))
            .or_else(|| self.signatures.get(name.as_str()))?;
        self.hands_nothing_over(signature).then(|| (expression_span(expression), name.clone()))
    }

    /// Rejects a value that is a direct call to a verb returning nothing
    /// before type checks that would report it as an unknown type.
    pub(in crate::semantic) fn reject_void_value(
        &self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        match self.void_call(expression) {
            Some((span, callee)) => {
                Err(SemanticError { kind: SemanticErrorKind::VoidValue { callee }, span })
            }
            None => Ok(()),
        }
    }

    /// Rejects the unterminated last statement of a block that supplies the
    /// value of an `if` or `case` expression when it calls a verb returning
    /// nothing. REQ-OWN-0097: a block that leaves on every path supplies none.
    pub(in crate::semantic) fn reject_void_block_value(
        &self,
        block: &crate::ast::Block,
    ) -> Result<(), SemanticError> {
        match block.statements.last() {
            Some(Stmt::Expression { expression, span, .. })
                if !block.always_leaves() && span.end == expression_span(expression).end =>
            {
                self.reject_void_value(expression)
            }
            _ => Ok(()),
        }
    }
}
