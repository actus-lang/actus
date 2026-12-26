//! What the arms of a `case` hand over, joined while the arms are judged one after the other.

use crate::ast::CaseBranch;
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::expression_types::agreed_yield;

use super::analyzer::{Analyzer, canonical_type_name};
use super::coverage::case_body_tail;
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

impl ArmValue {
    /// What the `case` hands over: what its arms agree on, held as the first of them hands it
    /// over. The place that receives the value judges it as it judges any value, so arms that
    /// agree with each other and not with the place are the mismatch of the place
    /// (REQ-TYPE-0059). Where every arm leaves, nothing arrives and the `case` names the type that
    /// the place `expected`, or, without such a place, what an arm is written with, when the value
    /// is used.
    /// REQ-CLEAN-0048, REQ-CG-0081
    /// REQ-STD-0020, REQ-CG-0054: arms that hand over a box to a place that takes its contents
    /// hand over the box, so the `case` does: the place reads the contents, as it does of a
    /// box that no conditional chose.
    pub(super) fn yielded(
        self,
        expected: Option<NodeYield>,
        value_used: bool,
    ) -> Option<NodeYield> {
        self.agreed.or(expected).or(self.first.filter(|_| value_used))
    }
}

impl Analyzer {
    /// Joins what `branch` hands over into `value` and gives it back; an arm that hands over
    /// something else is a type mismatch (E1025). It is read while the scope of the arm is open.
    /// REQ-TYPE-0059, REQ-CLEAN-0048
    /// REQ-TYPE-0056: where a place receives the value of the `case` (`received`), an unsuffixed
    /// integer literal that is the value of an arm takes the integer type that the place
    /// expects and has to fit it (E1068), whether the arm writes it as an expression or as
    /// the last statement of a block.
    pub(super) fn join_arm(
        &self,
        value: &mut ArmValue,
        branch: &CaseBranch,
        received: bool,
    ) -> Result<Option<NodeYield>, SemanticError> {
        if let (true, Some(expected), Some((literal, _))) =
            (received, self.expected_expression_type.as_ref(), case_body_tail(&branch.body))
            && literal_takes_type(&canonical_type_name(expected), literal)
        {
            self.validate_expected_literal(literal, expected)?;
        }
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
