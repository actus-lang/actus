//! The end of a command. Every directory that the command made for itself and every process that
//! it waits for is in one list. Whoever ends the command, a signal or the command itself, takes
//! the list first, so nothing is added to it any more, ends the processes and removes the
//! directories.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use super::directory::remove_tree;
use super::platform;

/// What the command has to end and to remove.
#[derive(Default)]
pub(super) struct Owned {
    pub(super) directories: Vec<PathBuf>,
    pub(super) processes: Vec<platform::ProcessId>,
}

static OWNED: Mutex<Owned> = Mutex::new(Owned { directories: Vec::new(), processes: Vec::new() });
/// Whether the command answers an interrupt itself, and whether one has arrived.
static AWAITED: AtomicBool = AtomicBool::new(false);
static ARRIVED: AtomicBool = AtomicBool::new(false);

/// The list, held by nobody else while the value lives.
pub(super) fn owned() -> MutexGuard<'static, Owned> {
    OWNED.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Owned {
    /// Ends the processes, then removes the directories they may have written to.
    fn release(&mut self) {
        platform::end_processes(&std::mem::take(&mut self.processes));
        for directory in std::mem::take(&mut self.directories) {
            let _ = remove_tree(&directory);
        }
    }
}

/// From now on a signal that ends the command takes what the command owns with it. The binary
/// asks for this; a program that uses the compiler as a library keeps its own signals.
///
/// REQ-CLI-0035
pub(crate) fn listen() -> Result<(), String> {
    static LISTENING: OnceLock<Result<(), String>> = OnceLock::new();
    LISTENING.get_or_init(|| platform::listen(interrupt_is_awaited, release_for_the_end)).clone()
}

/// Whether the interrupt that arrived is the command's to answer.
fn interrupt_is_awaited() -> bool {
    let awaited = AWAITED.load(Ordering::SeqCst);
    if awaited {
        ARRIVED.store(true, Ordering::SeqCst);
    }
    awaited
}

/// Releases what the command owns and keeps the list: the process ends now.
fn release_for_the_end() {
    let mut live = owned();
    live.release();
    std::mem::forget(live);
}

/// Answers whether the user has interrupted the command, which goes on until it asks.
pub(crate) fn await_interrupt() -> Result<impl Fn() -> bool, String> {
    listen()?;
    AWAITED.store(true, Ordering::SeqCst);
    platform::hear_interrupt()?;
    Ok(|| ARRIVED.load(Ordering::SeqCst))
}

/// Ends the process with `status`, without what another thread of it still owns.
///
/// REQ-CLI-0035
pub(crate) fn leave(status: i32) -> ! {
    release_for_the_end();
    std::process::exit(status)
}

/// Performs `action` as a whole: a signal that arrives meanwhile ends the command after it.
///
/// REQ-CLI-0036
pub(crate) fn undisturbed<T>(action: impl FnOnce() -> T) -> T {
    let _live = owned();
    action()
}
