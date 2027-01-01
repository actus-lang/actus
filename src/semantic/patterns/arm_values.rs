//! What the arms of a `case` hand over, joined while the arms are judged one after the other.

use crate::ast::CaseBranch;
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::expression_types::agreed_yield;

use super::analyzer::Analyzer;
use super::errors::{SemanticError, SemanticErrorKind};

/// What the arms of a `case` that are judged so far hand over.
#[derive(Default)]
pub(super) struct ArmValue {
    /// What the arms that stay agree on.
    pub(super) agreed: Option<NodeYield>,
    /// What the first arm that hands nothing over is written with: a value after it has left, or
    /// a value that only some of its paths have.
    pub(super) first: Option<NodeYield>,
}

impl Analyzer {
    /// Joins what `branch` hands over into `value` and gives it back; an arm that hands over
    /// something else is a type mismatch (E1025). It is read while the scope of the arm is open.
    /// REQ-TYPE-0059, REQ-CLEAN-0048
    pub(super) fn join_arm(
        &self,
        value: &mut ArmValue,
        branch: &CaseBranch,
        received: bool,
    ) -> Result<Option<NodeYield>, SemanticError> {
        let handed = self.arm_yield(&branch.body, received);
        if value.first.is_none() && handed.is_none() {
            value.first = self.written_yield(&branch.body);
        }
        if let (Some(agreed), Some(other)) = (value.agreed, handed) {
            let Some(joined) = agreed_yield(agreed, other) else {
                let (expected, found) = self.differing_yields(value.agreed, handed, branch.span);
                return Err(arm_mismatch(expected, found, branch.span));
            };
            value.agreed = Some(joined);
        } else {
            value.agreed = value.agreed.or(handed);
        }
        Ok(handed)
    }
}

/// The arms of a `case` do not hand over one type.
pub(super) fn arm_mismatch(expected: String, found: String, span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::TypeMismatch {
            callee: "case".to_owned(),
            parameter: "branches".to_owned(),
            expected,
            found,
        },
        span,
    }
}
