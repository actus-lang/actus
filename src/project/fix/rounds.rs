use crate::project::check::{CheckOutcome, ProjectSourceRoots, SourceOverlay};

use super::outcome::{FixFailure, FixRound, ListedFix};
use super::round_plan::{RoundPlan, plan_round};
use super::texts::FileTexts;

/// The most rounds one run applies (REQ-CLI-0002).
pub(super) const ROUND_LIMIT: usize = 1000;

/// How the rounds ended.
#[derive(Debug)]
pub(super) struct RoundsEnd {
    pub(super) rounds: Vec<FixRound>,
    pub(super) texts: FileTexts,
    /// The last check, with the fixes applied so far in place.
    pub(super) remaining: CheckOutcome,
    pub(super) review: Vec<ListedFix>,
    pub(super) unwritten: Vec<ListedFix>,
    pub(super) failure: Option<FixFailure>,
}

/// Fixes the program in rounds on overlays (REQ-CLI-0002, REQ-CLI-0003): each
/// round checks the program with the texts so far, plans the safe fixes of the
/// check and applies them to the texts. The rounds end when a check offers no
/// safe fix to apply, when a round changes no text, or, as a failure, after
/// `limit` rounds that applied fixes. `check` runs the check on the overlays
/// it is given. Nothing is written here.
pub(super) fn run_rounds(
    check: &mut dyn FnMut(Vec<SourceOverlay>) -> CheckOutcome,
    roots: &ProjectSourceRoots,
    limit: usize,
) -> RoundsEnd {
    let mut texts = FileTexts::default();
    let mut rounds: Vec<FixRound> = Vec::new();
    loop {
        let remaining = check(texts.overlays());
        let plan = match plan_round(&remaining, roots, &mut texts) {
            Ok(plan) => plan,
            Err(message) => {
                let failure = Some(FixFailure::Internal(message));
                return end(rounds, texts, remaining, RoundPlan::default(), failure);
            }
        };
        if plan.chosen.is_empty() {
            return end(rounds, texts, remaining, plan, None);
        }
        if rounds.len() >= limit {
            let failure = Some(FixFailure::RoundLimit { rounds: limit });
            return end(rounds, texts, remaining, plan, failure);
        }
        let fixes = plan.chosen.iter().map(|chosen| chosen.candidate.applied()).collect();
        if !texts.apply(&plan.chosen) {
            return end(rounds, texts, remaining, plan, None);
        }
        rounds.push(FixRound { round: rounds.len() + 1, fixes });
    }
}

fn end(
    rounds: Vec<FixRound>,
    texts: FileTexts,
    remaining: CheckOutcome,
    plan: RoundPlan,
    failure: Option<FixFailure>,
) -> RoundsEnd {
    RoundsEnd { rounds, texts, remaining, review: plan.review, unwritten: plan.unwritten, failure }
}
