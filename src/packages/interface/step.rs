use std::cmp::Ordering;

use crate::packages::identity::Version;

/// How far a release moves from the version before it. The order is the
/// order of the steps.
///
/// REQ-PKG-0050
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum VersionStep {
    Patch,
    Minor,
    Major,
}

/// The step a change needs after `previous`. From 1.0.0 on it is the step of
/// the change; before 1.0.0 the steps shift one place (a breaking change is a
/// minor step, anything else a patch), as semantic versioning allows.
///
/// REQ-PKG-0050
pub fn required_step(change: VersionStep, previous: &Version) -> VersionStep {
    if previous.major > 0 {
        return change;
    }
    match change {
        VersionStep::Major => VersionStep::Minor,
        VersionStep::Minor | VersionStep::Patch => VersionStep::Patch,
    }
}

/// The step `next` is after `previous`, or `None` when `next` is not higher.
/// Before 1.0.0 a minor bump counts as a minor step, a major bump as major.
///
/// REQ-PKG-0050
pub fn release_step(previous: &Version, next: &Version) -> Option<VersionStep> {
    if next.cmp(previous) != Ordering::Greater {
        return None;
    }
    if next.major != previous.major {
        Some(VersionStep::Major)
    } else if next.minor != previous.minor {
        Some(VersionStep::Minor)
    } else {
        Some(VersionStep::Patch)
    }
}
