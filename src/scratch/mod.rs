//! What a command makes for itself and does not leave behind: directories of its own, the
//! processes it waits for, and the replacement of a file as a whole (ADR-0155). The program of the
//! user is no such process: the command stands in for it until it ends.

mod attended;
mod directory;
mod interruption;
mod replacement;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(test)]
mod tests;

pub(crate) use attended::{
    AttendedProcess, output, output_unless, output_up_to, stand_in_for, status,
};
pub(crate) use directory::{ScratchDirectory, directory_of, remove_tree};
pub(crate) use interruption::{
    await_interrupt, end_line, ended_as, leave, listen, status_of, undisturbed,
};
pub(crate) use replacement::{FileAccess, named_file, replace_file};

#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
use windows as platform;
