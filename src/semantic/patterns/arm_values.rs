//! The type of the value that the arms of a `case` hand over.
use crate::ast::{CaseBody, CaseBranch, Expr, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::coverage::case_body_tail;
use super::errors::{SemanticError, SemanticErrorKind};

/// What the arms of a `case` yield.
#[derive(Default)]
pub(super) struct ArmValue {
    /// The spelling of the type that the arms agree on.
    pub(super) name: Option<String>,
    /// That type as the first arm that has it gives it, with the identity of what it names.
    pub(super) agreed: Option<TypeName>,
    /// The spelling of the type of the first value, also when the arm writes a `;` after it.
    pub(super) written: Option<String>,
    /// That type as its arm gives it, with the identity of what it names.
    pub(super) first: Option<TypeName>,
}

impl ArmValue {
    /// The type of the value of the `case`: the type that its arms agree on, like the type of
    /// an `if`. The place that receives the value judges that type as it judges the type of
    /// any expression, so arms that agree with each other and not with the place are the
    /// mismatch of the place (REQ-TYPE-0059). Where the arms agree on the type `expected` that
    /// the place declares, or give no type of their own (literals that the place settles,
    /// arms that all leave), the `case` has the type of the place, held by the role of the
    /// place and not by one of the type. Without such a place and without a type that the
    /// arms agree on, it is the type of the first value that an arm writes, when the value
    /// is used.
    /// REQ-CLEAN-0048
    /// REQ-CG-0049: the type is the one that an arm gave, with the identity of what it names.
    /// It is never read back from the spelling of the type, so two declarations that are
    /// spelled alike stay two types.
    /// REQ-STD-0020, REQ-CG-0054: arms that hand over a box to a place that takes its contents
    /// hand over the box, so the `case` does: the place reads the contents, as it does of a
    /// box that no conditional chose.
    pub(super) fn yielded(self, expected: Option<&TypeName>, value_used: bool) -> Option<TypeName> {
        let received =
            expected.map(|expected| TypeName { reference_role: None, ..expected.clone() });
        let agrees = |received: &TypeName| {
            let spelled = super::analyzer::canonical_type_name(received);
            self.name.as_ref().is_none_or(|name| *name == spelled)
        };
        match received {
            Some(received) if agrees(&received) => Some(received),
            Some(received) => self.agreed.or(Some(received)),
            None if self.name.is_some() => self.agreed,
            None if value_used => self.first,
            None => None,
        }
    }
}
impl Analyzer {
    /// Notes the type of the value that the arm `body` yields in `value`. It is read while the
    /// scope of the arm is open: the last expression may name a binding of the arm.
    /// REQ-CLEAN-0048
    pub(super) fn note_arm_value(
        &self,
        value: &mut ArmValue,
        body: &CaseBody,
        case_span: SourceSpan,
    ) {
        let Some((tail, _)) = case_body_tail(body) else { return };
        if value.written.is_none() {
            value.written = self.expression_type_name(tail).filter(|name| name != "Void");
            value.first = value.written.as_ref().and_then(|_| self.arm_value_type(tail, case_span));
        }
    }

    /// The type of the value that the arm `body` of the `case` at `case_span` hands over, with
    /// the identity of what it names: the type of the first expression through which the arm
    /// hands a value over, which is an arm of the `if` statement that ends the arm where the
    /// arm ends with one (REQ-OWN-0111, REQ-TYPE-0061).
    fn arm_body_type(&self, body: &CaseBody, case_span: SourceSpan) -> Option<TypeName> {
        let ends = crate::semantic::expression_types::staying_arm_ends(body);
        ends.into_iter().find_map(|end| self.arm_value_type(end, case_span))
    }

    /// The spelling of the type of the value of the arm `body`. REQ-TYPE-0060: where a place
    /// receives the value of the `case` (`received`), the expression that ends a block arm is
    /// the value of the arm also when it is written with a `;` (REQ-TYPE-0019 in ADR-0090).
    fn arm_type_name(&self, body: &CaseBody, received: bool) -> Option<String> {
        let written = super::analyzer::case_branch_type(self, body);
        let terminated = || match body {
            CaseBody::Block(_) if received && !body.always_leaves() => case_body_tail(body),
            _ => None,
        };
        written.or_else(|| {
            let (tail, _) = terminated()?;
            self.expression_type_name(tail).filter(|name| name != "Void")
        })
    }

    /// The type of `tail`, the value of an arm of the `case` at `case_span`, with the identity
    /// of what it names: the one that the analysis resolved, or the builtin type of a value
    /// that has no other, like the number that an intrinsic gives.
    /// REQ-CG-0049
    fn arm_value_type(&self, tail: &Expr, case_span: SourceSpan) -> Option<TypeName> {
        self.resolved_type_name(tail).or_else(|| self.builtin_type_name(tail, case_span))
    }

    /// Joins the type of the value of `branch` into the type of the `case` at `case_span`;
    /// an arm of another type is a type mismatch (E1025).
    /// REQ-TYPE-0056: where a place receives the value of the `case` (`received`), an unsuffixed
    /// integer literal that is the value of an arm takes the integer type that the place
    /// expects and has to fit it (E1068), whether the arm writes it as an expression or as
    /// the last statement of a block.
    pub(super) fn merge_arm_type(
        &self,
        value: &mut ArmValue,
        branch: &CaseBranch,
        received: bool,
        case_span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let literal_type = self.arm_literal_type(&branch.body);
        if let (true, Some(_), Some(expected), Some((literal, _))) = (
            received,
            literal_type.as_ref(),
            self.expected_expression_type.as_ref(),
            case_body_tail(&branch.body),
        ) {
            self.validate_expected_literal(literal, expected)?;
        }
        let Some(candidate) = literal_type.or_else(|| self.arm_type_name(&branch.body, received))
        else {
            return Ok(());
        };
        if let Some(expected) = value.name.as_ref()
            && expected != &candidate
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::TypeMismatch {
                    callee: "case".to_owned(),
                    parameter: "branches".to_owned(),
                    expected: expected.clone(),
                    found: candidate,
                },
                span: branch.span,
            });
        }
        value.name = Some(candidate);
        if value.agreed.is_none() {
            value.agreed = self.arm_body_type(&branch.body, case_span);
        }
        Ok(())
    }

    /// The type of an arm whose value is an unsuffixed literal: the integer or
    /// the floating type that the `case` is declared to produce, the way the
    /// arm of an `if` takes it (ADR-0119, BUG-0150, REQ-TYPE-0064).
    fn arm_literal_type(&self, body: &CaseBody) -> Option<String> {
        let expected =
            super::analyzer::canonical_type_name(self.expected_expression_type.as_ref()?);
        let (tail, _) = case_body_tail(body)?;
        crate::semantic::calls::shapes::literal_takes_type(&expected, tail).then_some(expected)
    }
}
