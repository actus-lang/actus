use crate::project::check::{CheckRequest, ProjectSourceRoots, SourceOverlay, run_project_check};

use super::atomic_write::write_atomically;
use super::outcome::{ChangedFile, FixFailure, FixOutcome, FixRequest};
use super::rounds::{ROUND_LIMIT, RoundsEnd, run_rounds};

/// Fixes the project of `request` (ADR-0135, REQ-CLI-0001, REQ-CLI-0005): runs the rounds on overlays and,
/// unless this is a dry run or a round failed, writes every changed source
/// once. The lockfile policy is the one of `actus check`, so the lockfile is
/// read and never written (ADR-0009).
pub(crate) fn run_project_fix(request: &FixRequest) -> FixOutcome {
    let roots =
        ProjectSourceRoots::of_input(request.input.as_deref(), request.mode, &request.policy)
            .unwrap_or_default();
    let mut check = |overlays: Vec<SourceOverlay>| {
        run_project_check(&CheckRequest {
            input: request.input.clone(),
            mode: request.mode,
            overlays,
            policy: request.policy.clone(),
        })
    };
    finish(request.dry_run, run_rounds(&mut check, &roots, ROUND_LIMIT))
}

/// The outcome of finished rounds, after the write of the changed files. A
/// failure of the rounds writes nothing (REQ-CLI-0003); a dry run never writes
/// (REQ-CLI-0004).
pub(super) fn finish(dry_run: bool, end: RoundsEnd) -> FixOutcome {
    let mut failure = end.failure;
    let files = if failure.is_none() { end.texts.into_changed() } else { Vec::new() };
    if failure.is_none() && !dry_run {
        failure = write_files(&files).err();
    }
    FixOutcome {
        dry_run,
        rounds: end.rounds,
        files,
        review: end.review,
        unwritten: end.unwritten,
        remaining: end.remaining,
        failure,
    }
}

/// Writes each changed file, in path order, and stops at the first failure.
fn write_files(files: &[ChangedFile]) -> Result<(), FixFailure> {
    for file in files {
        write_atomically(&file.target, &file.fixed).map_err(|error| {
            FixFailure::Write(format!("cannot write `{}`: {error}", file.path.display()))
        })?;
    }
    Ok(())
}
