//! The join of the arms of an `if` or a `case` (REQ-OWN-0013, ADR-0153): whether the arms
//! that stay agree on every binding declared before the conditional, which owners the short
//! form releases at the end of an arm, and the one state each binding has after the join.

use std::collections::BTreeMap;

use crate::ast::{BindingOrigin, Block, Expr, IfBranch, Role, Stmt};
use crate::lexer::SourceSpan;
use crate::semantic::implied_releases::ArmRelease;
use crate::semantic::model::VerbBody;
use crate::semantic::state::{AccessState, OwnershipState};

use super::super::errors::{Conditional, SemanticError, SemanticErrorKind, describe_branch_state};
use super::{Analyzer, expression_span};

/// The ownership and access state of one binding at the end of an arm.
pub(in crate::semantic) type BranchState = (OwnershipState, AccessState);

/// How an arm that stays (REQ-OWN-0097) ends: the state of every binding declared before the
/// conditional, and the owners among them that a conditional inside the arm ended in
/// different ways (REQ-OWN-0116).
pub(in crate::semantic) struct ArmEnd {
    /// The arm, as `ArmRelease::arm` counts the arms of a conditional.
    pub(in crate::semantic) arm: usize,
    pub(in crate::semantic) states: Vec<BranchState>,
    pub(in crate::semantic) ended_apart: BTreeMap<usize, Conditional>,
}

/// What the arms that stay say of one binding.
enum Verdict {
    /// Every arm leaves the binding in one state, or the binding is a scalar of an instance of
    /// a generic verb, which is dropped after the conditional when an arm dropped it.
    Same,
    /// No arm holds the owner: some handed it over, the others released it (REQ-OWN-0109).
    EndedApart,
    /// Some arms ended the owner and the listed arms, by position in the arm list, still hold
    /// it: the short form releases it where each of them ends (REQ-OWN-0111).
    Release(Vec<usize>),
    /// The arms disagree (REQ-OWN-0115).
    Differs,
}

/// What ends a block as its value ([`Analyzer::block_value`]).
pub(in crate::semantic) enum BlockValue<'a> {
    /// The expression that the block ends in.
    Expression(&'a Expr),
    /// The `if` statement that the block ends in, which is the value of the block.
    If { then_branch: &'a Block, else_branch: Option<&'a IfBranch> },
}

fn is_ended(state: &BranchState) -> bool {
    matches!(state.0, OwnershipState::Moved | OwnershipState::Dropped)
}

impl Analyzer {
    /// The end of the arm `arm` of a conditional before which `count` bindings were declared.
    pub(in crate::semantic) fn arm_end(&self, arm: usize, count: usize) -> ArmEnd {
        ArmEnd {
            arm,
            states: self.snapshot_binding_prefix(count),
            ended_apart: self.ended_apart.clone(),
        }
    }

    /// Joins the arms that stay of the conditional `construct` at `span` and returns the state
    /// of every binding declared before it; `None` when every arm leaves. The owners that the
    /// arms ended in different ways are the ones of `ended_apart` afterwards.
    ///
    /// REQ-OWN-0010, REQ-OWN-0013: the arms agree on every binding, or the conditional is
    /// `E1061`. REQ-OWN-0109: an owner handed over on some arms and released on the others is
    /// in one state. REQ-OWN-0111: an owner that some arms ended and others still hold is
    /// released at the end of those; the release is recorded for the statements that the
    /// analysis writes. REQ-OWN-0115: every other disagreement stays `E1061`.
    pub(in crate::semantic) fn join_arms(
        &mut self,
        arms: &[ArmEnd],
        construct: Conditional,
        span: SourceSpan,
    ) -> Result<Option<Vec<BranchState>>, SemanticError> {
        let Some(first) = arms.first() else { return Ok(None) };
        let verdicts =
            (0..first.states.len()).map(|index| self.arm_verdict(arms, index)).collect::<Vec<_>>();
        self.reject_differing_arms(arms, &verdicts, construct, span)?;
        let mut joined = first.states.clone();
        let mut ended_apart = BTreeMap::new();
        for (index, verdict) in verdicts.into_iter().enumerate() {
            let known = arms.iter().find_map(|arm| arm.ended_apart.get(&index).copied());
            let ended = arms.iter().map(|arm| &arm.states[index]).find(|state| is_ended(state));
            let apart = match verdict {
                Verdict::Same => known.filter(|_| ended.is_some()),
                Verdict::EndedApart => Some(construct),
                Verdict::Release(holders) => {
                    self.record_releases(arms, &holders, index, construct, span);
                    let dropped_alone = known.is_none()
                        && arms.iter().map(|arm| &arm.states[index]).all(|state| {
                            !is_ended(state) || matches!(state.0, OwnershipState::Dropped)
                        });
                    (!dropped_alone).then_some(construct)
                }
                Verdict::Differs => unreachable!("arms that differ were rejected above"),
            };
            if let Some(ended) = ended {
                // One state for an owner that no arm holds.
                let ownership =
                    if apart.is_some() { OwnershipState::Moved } else { ended.0.clone() };
                joined[index] = (ownership, ended.1.clone());
            }
            if let Some(construct) = apart {
                ended_apart.insert(index, construct);
            }
        }
        self.ended_apart = ended_apart;
        Ok(Some(joined))
    }

    /// What the arms say of the binding `index`.
    /// REQ-OWN-0109, REQ-OWN-0110, REQ-OWN-0111, REQ-OWN-0114, REQ-OWN-0115
    fn arm_verdict(&self, arms: &[ArmEnd], index: usize) -> Verdict {
        let states = arms.iter().map(|arm| &arm.states[index]).collect::<Vec<_>>();
        let first = states[0];
        let same_access = |state: &&BranchState| self.same_branch_access(&first.1, &state.1);
        if states.iter().all(|state| state.0 == first.0 && same_access(state)) {
            return Verdict::Same;
        }
        // A participant of an instance of a generic verb that is a scalar there
        // was judged as an owner in the generic verb; the instance releases nothing for it.
        if self.accepted && self.binding_is_scalar(index) && states.iter().all(same_access) {
            return Verdict::Same;
        }
        let holders = (0..states.len()).filter(|arm| !is_ended(states[*arm])).collect::<Vec<_>>();
        if holders.is_empty() {
            return if states.iter().all(same_access) {
                Verdict::EndedApart
            } else {
                Verdict::Differs
            };
        }
        if holders.len() < states.len() && self.is_released_by_name(index) {
            return Verdict::Release(holders);
        }
        Verdict::Differs
    }

    /// REQ-OWN-0114: whether the binding `index` is an owner that the verb holds and that the
    /// program names, so that a `drop` can be written for it.
    fn is_released_by_name(&self, index: usize) -> bool {
        let binding = &self.model.bindings[index];
        matches!(binding.role, Role::Erg | Role::Dat)
            && binding.origin == BindingOrigin::Written
            && !self.binding_is_scalar(index)
    }

    /// REQ-OWN-0115: the `E1061` of the first arm that leaves a binding in another state than
    /// the first arm does, for the first such binding.
    fn reject_differing_arms(
        &self,
        arms: &[ArmEnd],
        verdicts: &[Verdict],
        construct: Conditional,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let expected_states = &arms[0].states;
        for arm in arms.iter().skip(1) {
            for (index, (expected, found)) in expected_states.iter().zip(&arm.states).enumerate() {
                let differs =
                    expected.0 != found.0 || !self.same_branch_access(&expected.1, &found.1);
                if differs && matches!(verdicts[index], Verdict::Differs) {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::BranchStateMismatch {
                            name: self.written_name(index),
                            construct: construct.into(),
                            expected: describe_branch_state(&expected.0, &expected.1),
                            found: describe_branch_state(&found.0, &found.1),
                        },
                        span,
                    });
                }
            }
        }
        Ok(())
    }

    /// REQ-OWN-0111: when the `if` at `span` is the value of the block it ends, each of its
    /// arms ends in its value too: the expression, the `if` statement or the `else if` that
    /// ends it. A release is written before such a value.
    /// REQ-CLEAN-0098: when nothing receives the value of the `if`, nothing receives the values
    /// of its arms.
    pub(in crate::semantic) fn note_valued_arms(
        &mut self,
        span: SourceSpan,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
    ) {
        let conditional = (span.start, span.end);
        let valued = self.valued_if_tails.contains(&conditional);
        let unreceived = self.unreceived_values.contains(&conditional);
        if !valued && !unreceived {
            return;
        }
        let blocks = [
            Some(then_branch),
            else_branch.and_then(|branch| match branch {
                IfBranch::Block(block) => Some(block),
                IfBranch::ElseIf(_) => None,
            }),
        ];
        let mut tails = blocks
            .into_iter()
            .flatten()
            .filter_map(|block| match block.statements.last() {
                Some(Stmt::Expression { expression, .. }) => Some(expression.span()),
                Some(Stmt::If { span, .. }) => Some(*span),
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some(IfBranch::ElseIf(nested)) = else_branch {
            tails.push(nested.span());
        }
        let tails = tails.into_iter().map(|tail| (tail.start, tail.end)).collect::<Vec<_>>();
        if valued {
            self.valued_if_tails.extend(tails.iter().copied());
        }
        if unreceived {
            self.unreceived_values.extend(tails);
        }
    }

    /// REQ-OWN-0111: records that the owner `index` is released at the end of each of the arms
    /// `holders` of the conditional at `span`.
    fn record_releases(
        &mut self,
        arms: &[ArmEnd],
        holders: &[usize],
        index: usize,
        construct: Conditional,
        span: SourceSpan,
    ) {
        let body = self.model.verb_cleanups.last().expect("an arm stands in a verb body");
        let body = VerbBody { name: body.name.clone(), span: body.span };
        for holder in holders {
            self.arm_releases.push(ArmRelease {
                body: body.clone(),
                construct,
                conditional: span,
                arm: arms[*holder].arm,
                name: self.model.bindings[index].name.clone(),
                declared: index,
            });
        }
    }

    /// What ends each arm of an `if` that hands a value over, `None` for an arm that stays and
    /// ends in no value and for the missing `else`. An arm that leaves hands nothing over
    /// (REQ-OWN-0097) and gives the `if` no type. Where every arm leaves nothing after the `if`
    /// is reached, and the values that are written after the arms have left type the unreached
    /// uses.
    /// REQ-TYPE-0019, REQ-OWN-0111
    pub(in crate::semantic) fn if_ends<'a>(
        &self,
        then_branch: &'a Block,
        else_branch: Option<&'a IfBranch>,
    ) -> impl Iterator<Item = Option<BlockValue<'a>>> {
        let unreached =
            then_branch.always_leaves() && else_branch.is_some_and(IfBranch::always_leaves);
        let end = |block: &'a Block| match unreached || !block.always_leaves() {
            true => Some(self.block_end(block)),
            false => None,
        };
        let otherwise = match else_branch {
            Some(IfBranch::Block(block)) => end(block),
            Some(IfBranch::ElseIf(nested)) => (unreached || !nested.arms_always_leave())
                .then_some(Some(BlockValue::Expression(nested))),
            None => Some(None),
        };
        [end(then_branch), otherwise].into_iter().flatten()
    }

    /// REQ-TYPE-0019, REQ-OWN-0111: what ends `block` as the value of the block. An expression
    /// written without `;` is that value. In an arm of an `if` that ends an arm as its value,
    /// the last expression is the value whether it is written with `;` or without, and an
    /// `if` statement that ends the arm is the value it chooses.
    /// REQ-OWN-0097: a block that leaves on every path hands no value over, whatever it ends in.
    pub(in crate::semantic) fn block_value<'a>(&self, block: &'a Block) -> Option<BlockValue<'a>> {
        if block.always_leaves() { None } else { self.block_end(block) }
    }

    /// What `block` is written with as its value, reached or not ([`Analyzer::block_value`]).
    fn block_end<'a>(&self, block: &'a Block) -> Option<BlockValue<'a>> {
        match block.statements.last()? {
            Stmt::Expression { expression, span, .. } => {
                let value = expression_span(expression);
                let valued = self.valued_if_tails.contains(&(value.start, value.end));
                (valued || span.end == value.end).then_some(BlockValue::Expression(expression))
            }
            Stmt::If { then_branch, else_branch, span, .. } => self
                .valued_if_tails
                .contains(&(span.start, span.end))
                .then_some(BlockValue::If { then_branch, else_branch: else_branch.as_ref() }),
            _ => None,
        }
    }
}
