//! Signals and processes of Linux and macOS.

use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ExitStatus};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use super::interruption::Answer;

pub(super) type ProcessId = libc::pid_t;

/// The time a process has to end itself before it is killed.
const GRACE: Duration = Duration::from_secs(2);
const BETWEEN_LOOKS: Duration = Duration::from_millis(5);

/// The end of the pipe that the signal handler writes the number of a signal to.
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
            loop {
                let signal = next_arrival(reader);
                let pass_on = |program| send(program, signal);
                if is_answered(signal == libc::SIGINT, &pass_on) {
                    continue;
                }
                release();
                end_by(signal);
            }
        })
        .map_err(|error| cannot_listen(&error))?;
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // A signal that is ignored at the start (`nohup`) stays ignored.
        if !is_ignored(signal) {
            hear(signal).map_err(|error| cannot_listen(&error))?;
        }
    }
    Ok(())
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

fn next_arrival(reader: libc::c_int) -> libc::c_int {
    let mut number = 0_u8;
    loop {
        // SAFETY: `number` has room for the one byte that is read.
        let read = unsafe { libc::read(reader, (&raw mut number).cast(), 1) };
        if read == 1 {
            return libc::c_int::from(number);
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
    // SAFETY: `arrived` calls nothing but `write`, which a handler may call, and the action is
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
    let number = signal.to_le_bytes()[0];
    // SAFETY: the descriptor is open as long as the process runs, `number` is one byte, and the
    // error number that the interrupted code may read is restored.
    unsafe {
        let error = error_number();
        let before = *error;
        libc::write(ARRIVALS.load(Ordering::SeqCst), (&raw const number).cast(), 1);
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
