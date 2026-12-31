//! What the arms of an `if` or a `case` hand over, joined by one rule (ADR-0148, step M1).
//!
//! REQ-CG-0081: a conditional hands over what its arms that stay do, and the arms agree. The records
//! of the expressions that end the arms answer; an arm is never judged again.

use crate::ast::{Block, CaseBody, Expr, HeldType, Holding, IfBranch, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::analyzer::BlockValue;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::patterns::case_body_tail;
use crate::semantic::types::differing_names;

use super::faults::{Arms, arm_ends, body_ends};
use super::literals::owned_default;
use super::table::NodeYield;
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    /// What the arms of the conditional `conditional` hand over; `None` when an arm that stays ends
    /// in no value. Where every arm leaves, it is what the first arm is written with after it has
    /// left. The type is the one of the arm, held as the arm hands it over: a place that receives the
    /// conditional judges it and never changes it.
    /// REQ-CG-0081, REQ-TYPE-0059, REQ-TYPE-0061
    pub(super) fn joined_arms(&self, conditional: &Expr) -> Option<NodeYield> {
        if conditional.always_leaves() {
            return self.first_yield(arm_ends(conditional, Arms::Written));
        }
        match conditional {
            Expr::If { then_branch, else_branch, .. } => {
                self.if_yield(then_branch, else_branch.as_ref())
            }
            Expr::Case { branches, .. } => {
                let received = self.conditional_is_received(conditional);
                let arms = branches.iter();
                arms.filter_map(|branch| self.arm_yield(&branch.body, received))
                    .reduce(|agreed, arm| agreed_yield(agreed, arm).unwrap_or(agreed))
            }
            _ => None,
        }
    }

    /// What the arm `body` of a `case` is written with as its value, whether it is reached or not.
    pub(in crate::semantic) fn written_yield(&self, body: &CaseBody) -> Option<NodeYield> {
        self.first_yield(body_ends(body, Arms::Written))
    }

    fn first_yield(&self, ends: Vec<&Expr>) -> Option<NodeYield> {
        ends.into_iter().find_map(|end| self.end_yield(end))
    }

    /// What `end`, the expression that ends an arm, hands over; `None` when it hands over nothing. A
    /// literal without a suffix takes the type of the place that receives the conditional, when it
    /// can, and is an `Int` or an `f64` otherwise (REQ-CG-0055). In an instance that gives `Void` to
    /// a type parameter, a participant without bytes is handed over (REQ-CG-0057).
    /// REQ-CG-0081, REQ-TYPE-0054
    fn end_yield(&self, end: &Expr) -> Option<NodeYield> {
        let handed = match end {
            literal if literal.is_plain_numeric_literal() => self.placed_literal(literal),
            Expr::If { .. } | Expr::Case { .. } if !end.always_leaves() => self.joined_arms(end)?,
            _ => self.yield_of(end),
        };
        match handed {
            NodeYield::Leaves { named } => named.map(NodeYield::Value),
            NodeYield::Nothing if !self.void_participants.contains(&end.id()) => None,
            handed => Some(handed),
        }
    }

    /// The value of the open literal `literal`, which ends an arm.
    fn placed_literal(&self, literal: &Expr) -> NodeYield {
        let expected = self.expected_expression_type.as_ref();
        let taken = expected
            .filter(|expected| literal_takes_type(&canonical_type_name(expected), literal))
            .and_then(|expected| HeldType::of(expected).ok());
        match taken {
            Some(held) => NodeYield::Value(HeldType { holding: Holding::Owned, ..held }),
            None => owned_default(literal),
        }
    }

    /// What `block`, an arm of an `if`, hands over; `None` when it leaves or ends in no value.
    /// REQ-TYPE-0019, REQ-OWN-0111, REQ-OWN-0097
    pub(in crate::semantic) fn block_yield(&self, block: &Block) -> Option<NodeYield> {
        self.block_value_yield(self.block_value(block)?)
    }

    fn block_value_yield(&self, value: BlockValue<'_>) -> Option<NodeYield> {
        match value {
            BlockValue::Expression(expression) => self.end_yield(expression),
            BlockValue::If { then_branch, else_branch } => self.if_yield(then_branch, else_branch),
        }
    }

    /// What the `else` part `branch` of an `if` hands over.
    pub(in crate::semantic) fn else_yield(&self, branch: &IfBranch) -> Option<NodeYield> {
        match branch {
            IfBranch::Block(block) => self.block_yield(block),
            IfBranch::ElseIf(nested) => self.end_yield(nested),
        }
    }

    /// What an `if` with these arms hands over: what every arm that stays does, when they agree.
    fn if_yield(&self, then_branch: &Block, otherwise: Option<&IfBranch>) -> Option<NodeYield> {
        let mut arms = self.if_ends(then_branch, otherwise).map(|end| self.block_value_yield(end?));
        let first = arms.next()??;
        arms.try_fold(first, |agreed, arm| agreed_yield(agreed, arm?))
    }

    /// What the arm `body` of a `case` hands over; `None` when it leaves or ends in no value. Where
    /// a place receives the `case` (`received`), the expression that ends a block is the value of
    /// the arm also when it is written with a `;`.
    /// REQ-TYPE-0060, REQ-TYPE-0019
    pub(in crate::semantic) fn arm_yield(
        &self,
        body: &CaseBody,
        received: bool,
    ) -> Option<NodeYield> {
        if body.always_leaves() {
            return None;
        }
        let block = match body {
            CaseBody::Expression(value) => return self.end_yield(value),
            CaseBody::Block(block) => block,
        };
        self.block_yield(block).or_else(|| {
            let (tail, _) = case_body_tail(body).filter(|_| received)?;
            self.end_yield(tail)
        })
    }

    /// The type that `handed` names, written at `span`: `Void` for nothing.
    /// REQ-CG-0078
    pub(in crate::semantic) fn yielded_type(
        &self,
        handed: NodeYield,
        span: SourceSpan,
    ) -> TypeName {
        match handed.named_type() {
            Some(held) => self.spelled(held, span),
            None => TypeName::builtin("Void", Vec::new(), None, span),
        }
    }

    /// How a message names the types `first` and `other`, which two arms hand over and which
    /// differ; `None` is an arm that hands nothing over.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn differing_yields(
        &self,
        first: Option<NodeYield>,
        other: Option<NodeYield>,
        span: SourceSpan,
    ) -> (String, String) {
        let written = |handed: Option<NodeYield>| {
            self.yielded_type(handed.unwrap_or(NodeYield::Nothing), span)
        };
        differing_names(&written(first), &written(other))
    }
}

/// What a conditional hands over when one arm hands over `first` and another one `other`: a value of
/// their type, which is owned when both own it. Beside an arm that only observes, the whole is only
/// observed, because its receiver cannot tell which arm was taken. `None` when the arms disagree.
/// REQ-CG-0081, REQ-CG-0085
pub(in crate::semantic) fn agreed_yield(first: NodeYield, other: NodeYield) -> Option<NodeYield> {
    match (first, other) {
        _ if first == other => Some(first),
        (NodeYield::Value(first), NodeYield::Value(other))
            if first.ty == other.ty
                && [first.holding, other.holding].iter().all(|held| *held != Holding::Lent) =>
        {
            Some(NodeYield::Value(HeldType { holding: Holding::Observed, ..first }))
        }
        _ => None,
    }
}
