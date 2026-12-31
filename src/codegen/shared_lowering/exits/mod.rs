//! The exit lists of the semantic model with every owner resolved into the
//! bridge calls that release it (ADR-0125): one schedule per program, one set
//! of exits per verb body.
//!
//! The analyzer decides which owners each exit releases; this module only
//! looks up how each one is released, from the layouts of the program. Code
//! generation then runs the list of an exit where the exit is lowered and
//! derives nothing itself.

mod releases;
mod schedule;

pub(crate) use releases::{
    ArenaRelease, BoxConstruction, CleanupGuard, CleanupHop, CleanupStep, OwnerRelease,
    ScopeRelease, StepRelease,
};
pub(crate) use schedule::{CleanupInputs, CleanupSchedule, VerbExits, held_box_name};
