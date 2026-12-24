//! The end of a command. Every directory that the command made for itself and every process that
//! it waits for is in one list. Whoever ends the command, a signal or the command itself, takes
//! the list first, so nothing is added to it any more, ends the processes and removes the
//! directories. While the command stands in for a program of the user, whoever asks the command to
//! end asks the program, and the command ends as the program did.

use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use super::directory::remove_tree;
use super::platform;

/// Whether the command goes on after an interrupt (`true`) or another request to end, which the
/// second value passes on to a process.
pub(super) type Answer = fn(bool, &dyn Fn(platform::ProcessId)) -> bool;

/// What the command has to end and to remove.
#[derive(Default)]
pub(super) struct Owned {
    pub(super) directories: Vec<PathBuf>,
    pub(super) processes: Vec<platform::ProcessId>,
    /// The program of the user that the command stands in for while it runs.
    pub(super) program: Option<platform::ProcessId>,
}

static OWNED: Mutex<Owned> =
    Mutex::new(Owned { directories: Vec::new(), processes: Vec::new(), program: None });
/// Whether the command answers an interrupt itself, and whether one has arrived.
static AWAITED: AtomicBool = AtomicBool::new(false);
static ARRIVED: AtomicBool = AtomicBool::new(false);
/// The signal that ended the program that the command stood in for, or 0.
static ENDED_BY: AtomicI32 = AtomicI32::new(0);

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
    LISTENING.get_or_init(|| platform::listen(is_answered, release_for_the_end)).clone()
}

/// Whether the command goes on after what arrived, an interrupt or another request to end. A
/// program that the command stands in for gets the request (`pass_on`); an interrupt of the
/// terminal has reached it already.
///
/// REQ-CLI-0038
fn is_answered(is_interrupt: bool, pass_on: &dyn Fn(platform::ProcessId)) -> bool {
    if let Some(program) = owned().program {
        if !is_interrupt {
            pass_on(program);
        }
        return true;
    }
    let awaited = is_interrupt && AWAITED.load(Ordering::SeqCst);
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

/// Ends the process with `status`, without what another thread of it still owns; by a signal when
/// the command ends as a program that one ended ([`ended_as`]).
///
/// REQ-CLI-0035, REQ-CLI-0038
pub(crate) fn leave(status: i32) -> ! {
    release_for_the_end();
    platform::leave(status, ENDED_BY.load(Ordering::SeqCst))
}

/// The status of a command that ends as the program ended whose status is `ended`. It is the one
/// that a shell gives to a process that a signal ended, and [`leave`] ends by that signal.
///
/// REQ-CLI-0038
pub(crate) fn ended_as(ended: ExitStatus) -> i32 {
    ENDED_BY.store(platform::ending_signal(ended).unwrap_or(0), Ordering::SeqCst);
    status_of(ended)
}

/// The number that says how a program ended: its status, or 128 and the signal that ended it.
pub(crate) fn status_of(ended: ExitStatus) -> i32 {
    match platform::ending_signal(ended) {
        Some(signal) => 128 + signal,
        None => ended.code().unwrap_or(1),
    }
}

/// The line in which a command says how the program of the user ended.
pub(crate) fn end_line(ended: ExitStatus) -> String {
    match platform::ending_signal(ended) {
        Some(signal) => format!("process ended by signal {signal}"),
        None => format!("process exited with status {}", status_of(ended)),
    }
}

/// Performs `action` as a whole: a signal that arrives meanwhile ends the command after it.
///
/// REQ-CLI-0036
pub(crate) fn undisturbed<T>(action: impl FnOnce() -> T) -> T {
    let _live = owned();
    action()
}
