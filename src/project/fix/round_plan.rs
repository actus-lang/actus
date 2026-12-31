use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::diagnostics::FixApplicability;
use crate::project::check::{CheckOutcome, ProjectSourceRoots};

use super::candidates::{Candidate, candidates};
use super::outcome::ListedFix;
use super::source_scope::writable_source;
use super::texts::FileTexts;

/// A safe fix a round applies, with the canonical path of the file of each of
/// its edits (`keys[i]` is the file of `candidate.edits[i]`).
#[derive(Debug)]
pub(super) struct Chosen {
    pub(super) candidate: Candidate,
    pub(super) keys: Vec<PathBuf>,
}

/// What one round does with the fixes of one check.
#[derive(Debug, Default)]
pub(super) struct RoundPlan {
    pub(super) chosen: Vec<Chosen>,
    /// The `review` fixes, which are never applied (REQ-CLI-0001).
    pub(super) review: Vec<ListedFix>,
    /// The safe fixes with an edit in a source the command does not write
    /// (REQ-CLI-0005, REQ-CLI-0010).
    pub(super) unwritten: Vec<ListedFix>,
}

/// The plan of one round (REQ-CLI-0002, REQ-CLI-0008): the safe fixes of
/// `outcome` in the order of their first edit, each taken when every one of
/// its edits is in a source the command writes and overlaps no edit taken
/// before it in the round. A fix is taken whole or not at all. The error is a
/// fix whose edit does not fit the text it was made for.
pub(super) fn plan_round(
    outcome: &CheckOutcome,
    roots: &ProjectSourceRoots,
    texts: &mut FileTexts,
) -> Result<RoundPlan, String> {
    let mut plan = RoundPlan::default();
    let mut taken: BTreeMap<PathBuf, Vec<(usize, usize)>> = BTreeMap::new();
    for candidate in candidates(outcome) {
        if candidate.applicability == FixApplicability::Review {
            plan.review.push(candidate.listed(None));
            continue;
        }
        let keys = match resolve_keys(&candidate, roots) {
            Ok(keys) => keys,
            Err(reason) => {
                plan.unwritten.push(candidate.listed(Some(reason)));
                continue;
            }
        };
        validate(&candidate, &keys, texts)?;
        if conflicts(&candidate, &keys, &taken) {
            continue;
        }
        for (key, edit) in keys.iter().zip(&candidate.edits) {
            taken.entry(key.clone()).or_default().push((edit.span.start, edit.span.end));
        }
        plan.chosen.push(Chosen { candidate, keys });
    }
    Ok(plan)
}

/// The canonical file of each edit, or the reason the first one that cannot be
/// written cannot.
fn resolve_keys(
    candidate: &Candidate,
    roots: &ProjectSourceRoots,
) -> Result<Vec<PathBuf>, &'static str> {
    candidate
        .edits
        .iter()
        .map(|edit| writable_source(roots, &edit.path).map_err(|refusal| refusal.reason()))
        .collect()
}

/// Checks that every edit lies in the text of its file, on character
/// boundaries.
fn validate(candidate: &Candidate, keys: &[PathBuf], texts: &mut FileTexts) -> Result<(), String> {
    for (key, edit) in keys.iter().zip(&candidate.edits) {
        let text = texts.text(key, &edit.path)?;
        let (start, end) = (edit.span.start, edit.span.end);
        if start > end
            || end > text.len()
            || !text.is_char_boundary(start)
            || !text.is_char_boundary(end)
        {
            return Err(format!(
                "the fix `{}` of {} has an edit outside `{}`",
                candidate.title,
                candidate.code,
                edit.path.display()
            ));
        }
    }
    Ok(())
}

/// Whether an edit of `candidate` overlaps an edit already taken in the round,
/// or inserts at the same position as one.
fn conflicts(
    candidate: &Candidate,
    keys: &[PathBuf],
    taken: &BTreeMap<PathBuf, Vec<(usize, usize)>>,
) -> bool {
    keys.iter().zip(&candidate.edits).any(|(key, edit)| {
        let (start, end) = (edit.span.start, edit.span.end);
        taken.get(key).is_some_and(|spans| {
            spans.iter().any(|&(other_start, other_end)| {
                (start < other_end && other_start < end)
                    || (start == end && other_start == other_end && start == other_start)
            })
        })
    })
}
