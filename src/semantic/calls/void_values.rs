use crate::ast::{Expr, Stmt};
use crate::lexer::SourceSpan;

use super::VerbSignature;
use super::analyzer::{Analyzer, expression_span};
use super::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::NodeYield;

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

    /// Rejects the unterminated last statement of a block that supplies the
    /// value of an `if` or `case` expression when it calls a verb returning
    /// nothing. REQ-OWN-0097: a block that leaves on every path supplies none. REQ-OWN-0134: the
    /// block was judged, and the record of the call says what the callee gives.
    pub(in crate::semantic) fn reject_void_block_value(
        &self,
        block: &crate::ast::Block,
    ) -> Result<(), SemanticError> {
        let Some(Stmt::Expression {
            expression: tail @ Expr::Call { callee, id, .. }, span, ..
        }) = block.statements.last()
        else {
            return Ok(());
        };
        let supplied = !block.always_leaves() && span.end == expression_span(tail).end;
        if supplied && !self.instance_gives_void && self.recorded(*id) == Some(NodeYield::Nothing) {
            return Err(SemanticError {
                kind: SemanticErrorKind::VoidValue { callee: callee.clone() },
                span: expression_span(tail),
            });
        }
        Ok(())
    }
}
