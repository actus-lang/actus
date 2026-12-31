//! Loops in the analysis: the `for` statement, the moves a loop body makes and
//! the views it carries from one iteration to the next.

mod for_statement;
mod moves;
mod views;

pub(crate) use moves::LoopNames;
pub(crate) use views::LoopViews;
pub(in crate::semantic) use views::{Ended, WaitingCheck};
