//! Signals and processes of Linux and macOS.

use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ExitStatus};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use super::interruption::{Answer, Arrival, ProgramState};

pub(super) type ProcessId = libc::pid_t;

/// The time a process has to end itself before it is killed.
const GRACE: Duration = Duration::from_secs(2);
const BETWEEN_LOOKS: Duration = Duration::from_millis(5);

/// The signals that ask the command to end.
const REQUESTS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];

/// The end of the pipe that the signal handler writes to: the number of the signal, and the one of
/// the state of the program.
static ARRIVALS: AtomicI32 = AtomicI32::new(-1);

/// A process that the command waits for ends with the list, which needs its number.
pub(super) fn attend(child: &Child) -> ProcessId {
    number_of(child)
}

pub(super) fn number_of(child: &Child) -> ProcessId {
    ProcessId::try_from(child.id()).expect("a process number of the system")
}

/// Calls `release` and ends the process by the same signal when SIGINT, SIGTERM or SIGHUP
/// arrives, unless `is_answered`: the command goes on after an interrupt that it answers itself
/// and after a signal that a program of the user got.
pub(super) fn listen(is_answered: Answer, release: fn()) -> Result<(), String> {
    let reader = open_arrivals().map_err(|error| cannot_listen(&error))?;
    std::thread::Builder::new()
        .name("signals".to_owned())
        .spawn(move || {
            // The thread that waits for the program hears the signals: it has written down each one
            // that arrived before the end of the program when it goes on after that end.
            hold_requests(libc::SIG_BLOCK);
            loop {
                let (signal, program) = next_arrival(reader);
                let pass_on = |program| send(program, signal);
                let arrival = Arrival { is_interrupt: signal == libc::SIGINT, program };
                if is_answered(arrival, &pass_on) {
                    continue;
                }
                release();
                end_by(signal);
            }
        })
        .map_err(|error| cannot_listen(&error))?;
    for signal in REQUESTS {
        // A signal that is ignored at the start (`nohup`) stays ignored.
        if !is_ignored(signal) {
            hear(signal).map_err(|error| cannot_listen(&error))?;
        }
    }
    Ok(())
}

/// Blocks the signals of [`REQUESTS`] in this thread, or lets them through again.
fn hold_requests(how: libc::c_int) {
    // SAFETY: a set of signals is filled in before it is read, and the call changes this thread
    // only.
    unsafe {
        let mut requests: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&raw mut requests);
        for signal in REQUESTS {
            libc::sigaddset(&raw mut requests, signal);
        }
        libc::pthread_sigmask(how, &raw const requests, std::ptr::null_mut());
    }
}

/// Hears an interrupt also where it was ignored at the start: the command waits for it.
pub(super) fn hear_interrupt() -> Result<(), String> {
    hear(libc::SIGINT).map_err(|error| cannot_listen(&error))
}

fn cannot_listen(error: &io::Error) -> String {
    format!("cannot listen to signals: {error}")
}

/// Opens the pipe between the handler and the thread that answers; no process that the command
/// starts receives an end of it.
fn open_arrivals() -> io::Result<libc::c_int> {
    let mut ends = [0; 2];
    // SAFETY: `ends` has room for the two descriptors that `pipe` writes.
    succeeded(unsafe { libc::pipe(ends.as_mut_ptr()) })?;
    for end in ends {
        // SAFETY: `end` is a descriptor that `pipe` has just opened.
        succeeded(unsafe { libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC) })?;
    }
    ARRIVALS.store(ends[1], Ordering::SeqCst);
    Ok(ends[0])
}

fn succeeded(result: libc::c_int) -> io::Result<()> {
    if result == -1 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The next signal, and what the program did when it arrived.
fn next_arrival(reader: libc::c_int) -> (libc::c_int, ProgramState) {
    let mut arrival = [0_u8; 2];
    loop {
        // SAFETY: `arrival` has room for the two bytes that are read. The handler writes both at
        // once, and so few bytes are written to a pipe as a whole.
        let read = unsafe { libc::read(reader, arrival.as_mut_ptr().cast(), arrival.len()) };
        if read == 2 {
            return (libc::c_int::from(arrival[0]), ProgramState::of(arrival[1]));
        }
    }
}

fn is_ignored(signal: libc::c_int) -> bool {
    // SAFETY: a `sigaction` of zeros is a value of the type, and with no new action the call only
    // writes the present one to it.
    unsafe {
        let mut present: libc::sigaction = std::mem::zeroed();
        libc::sigaction(signal, std::ptr::null(), &raw mut present) == 0
            && present.sa_sigaction == libc::SIG_IGN
    }
}

fn hear(signal: libc::c_int) -> io::Result<()> {
    let handler: extern "C" fn(libc::c_int) = arrived;
    // SAFETY: `arrived` reads atomics and calls `write`, which a handler may do, and the action is
    // filled in before it is installed.
    succeeded(unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handler as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&raw mut action.sa_mask);
        libc::sigaction(signal, &raw const action, std::ptr::null_mut())
    })
}

extern "C" fn arrived(signal: libc::c_int) {
    let program = Arrival::now(signal == libc::SIGINT).program;
    let arrival = [signal.to_le_bytes()[0], program as u8];
    // SAFETY: the descriptor is open as long as the process runs, `arrival` has the two bytes, and
    // the error number that the interrupted code may read is restored.
    unsafe {
        let error = error_number();
        let before = *error;
        libc::write(ARRIVALS.load(Ordering::SeqCst), arrival.as_ptr().cast(), arrival.len());
        *error = before;
    }
}

/// The error number of the thread.
unsafe fn error_number() -> *mut libc::c_int {
    #[cfg(target_os = "linux")]
    // SAFETY: the function has no condition.
    unsafe {
        libc::__errno_location()
    }
    #[cfg(not(target_os = "linux"))]
    // SAFETY: the function has no condition.
    unsafe {
        libc::__error()
    }
}

/// The signal that ended the process whose status is `ended`.
pub(super) fn ending_signal(ended: ExitStatus) -> Option<i32> {
    ended.signal()
}

/// Ends this process by `signal`, or with `status` when that is 0.
pub(super) fn leave(status: i32, signal: libc::c_int) -> ! {
    if signal == 0 {
        std::process::exit(status)
    }
    write_no_image();
    end_by(signal)
}

/// The image of the program that a fault ended is the one to look at, and not one of the command.
fn write_no_image() {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `none` is a value of the type that the call reads. On Linux the attribute has no
    // condition, and an image that goes to a program has no limit.
    unsafe {
        libc::setrlimit(libc::RLIMIT_CORE, &raw const none);
        #[cfg(target_os = "linux")]
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
    }
}

/// Ends this process by `signal`, so that whoever waits for it sees the signal.
fn end_by(signal: libc::c_int) -> ! {
    // SAFETY: the calls have no condition; the default action of the signal ends the process.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        hold_requests(libc::SIG_UNBLOCK);
        libc::raise(signal);
        libc::_exit(128 + signal)
    }
}

/// Asks every process to end, so that one that owns directories removes them, and kills the ones
/// that are still there after the grace.
pub(super) fn end_processes(processes: &[ProcessId]) {
    for process in processes {
        send(*process, libc::SIGTERM);
    }
    let deadline = Instant::now() + GRACE;
    for process in processes {
        while !has_ended(*process, libc::WNOHANG) {
            if Instant::now() >= deadline {
                send(*process, libc::SIGKILL);
                has_ended(*process, 0);
                break;
            }
            std::thread::sleep(BETWEEN_LOOKS);
        }
    }
}

fn send(process: ProcessId, signal: libc::c_int) {
    // SAFETY: `process` is a child whose status nobody has read, so the number is still its own.
    unsafe { libc::kill(process, signal) };
}

/// Whether the child has ended; its status stays to be read. Without `WNOHANG` the call waits.
fn has_ended(process: ProcessId, options: libc::c_int) -> bool {
    let Ok(id) = libc::id_t::try_from(process) else { return true };
    // SAFETY: a `siginfo_t` of zeros is a value of the type, and the call writes only to it.
    unsafe {
        let mut found: libc::siginfo_t = std::mem::zeroed();
        let options = libc::WEXITED | libc::WNOWAIT | options;
        match libc::waitid(libc::P_PID, id, &raw mut found, options) {
            0 => found.si_signo != 0,
            _ => io::Error::last_os_error().raw_os_error() != Some(libc::EINTR),
        }
    }
}

/// Waits until the child has ended and leaves its status to be read.
pub(super) fn wait_for_end(child: &mut Child) -> io::Result<()> {
    while !has_ended(attend(child), 0) {}
    Ok(())
}
