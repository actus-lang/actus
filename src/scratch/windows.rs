//! Console events and processes of Windows.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{FALSE, HANDLE, TRUE};
use windows_sys::Win32::System::Console::{CTRL_C_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::core::BOOL;

pub(super) type ProcessId = u32;

/// The status of a process that its command ends.
const ENDED_WITH_THE_COMMAND: u32 = 1;

/// What the command does with an interrupt, and how it releases what it owns.
struct Answers {
    is_answered: fn() -> bool,
    release: fn(),
}

static ANSWERS: OnceLock<Answers> = OnceLock::new();

/// The job that holds every process the command waits for. The system closes it with the command,
/// however that ends, and ends what is in it.
fn job() -> HANDLE {
    static JOB: OnceLock<usize> = OnceLock::new();
    let handle = *JOB.get_or_init(|| {
        // SAFETY: a job without attributes and name has no condition, and the limits are read
        // from a value of the size that is given.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            job as usize
        }
    });
    handle as HANDLE
}

pub(super) fn attend(child: &Child) -> ProcessId {
    // SAFETY: both handles are open. A process that cannot join the job is ended by its owner.
    unsafe { AssignProcessToJobObject(job(), child.as_raw_handle() as HANDLE) };
    child.id()
}

/// Calls `release` when the user closes the console or interrupts the command; the system then
/// ends the process. An interrupt that the command answers itself does not end it.
pub(super) fn listen(is_answered: fn() -> bool, release: fn()) -> Result<(), String> {
    let _ = ANSWERS.set(Answers { is_answered, release });
    // SAFETY: `arrived` is a handler of the type that the call takes.
    if unsafe { SetConsoleCtrlHandler(Some(arrived), TRUE) } == FALSE {
        return Err(format!("cannot listen to signals: {}", io::Error::last_os_error()));
    }
    Ok(())
}

pub(super) fn hear_interrupt() -> Result<(), String> {
    Ok(())
}

unsafe extern "system" fn arrived(event: u32) -> BOOL {
    if let Some(answers) = ANSWERS.get() {
        if event == CTRL_C_EVENT && (answers.is_answered)() {
            return TRUE;
        }
        (answers.release)();
    }
    FALSE
}

pub(super) fn end_processes(processes: &[ProcessId]) {
    if !processes.is_empty() {
        // SAFETY: the job is open as long as the process runs.
        unsafe { TerminateJobObject(job(), ENDED_WITH_THE_COMMAND) };
    }
}

pub(super) fn wait_for_end(child: &mut Child) -> io::Result<()> {
    child.wait().map(|_| ())
}
