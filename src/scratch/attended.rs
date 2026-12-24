use std::io::{self, Read, Write};
use std::process::{Child, ChildStderr, Command, ExitStatus, Output, Stdio};
use std::thread::JoinHandle;
use std::time::Duration;

use super::interruption::owned;
use super::platform::{self, ProcessId};

/// The time between two questions whether a run is canceled.
const BETWEEN_LOOKS: Duration = Duration::from_millis(10);

/// A process that a command waits for: the linker, a test, `curl`. It ends with the command.
///
/// REQ-CLI-0035
pub(crate) struct AttendedProcess {
    child: Child,
    id: ProcessId,
}

impl AttendedProcess {
    pub(crate) fn start(command: &mut Command) -> io::Result<Self> {
        // The list is held over the start: a signal finds the process in it or finds no process.
        let mut live = owned();
        let child = command.spawn()?;
        let id = platform::attend(&child);
        live.processes.push(id);
        Ok(Self { child, id })
    }

    pub(crate) fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    /// The status of the process if it has ended.
    pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        // The number of a process is free for another one as soon as its status is read, so the
        // process leaves the list in the same moment.
        let mut live = owned();
        let status = self.child.try_wait()?;
        if status.is_some() {
            live.processes.retain(|id| *id != self.id);
        }
        Ok(status)
    }

    pub(crate) fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            platform::wait_for_end(&mut self.child)?;
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
        }
    }

    /// Ends the process now.
    pub(crate) fn end(&mut self) -> io::Result<()> {
        self.child.kill()?;
        self.wait().map(|_| ())
    }
}

impl Drop for AttendedProcess {
    fn drop(&mut self) {
        if matches!(self.try_wait(), Ok(None)) {
            let _ = self.end();
        }
    }
}

/// Runs `command` to its end with the streams of this process.
pub(crate) fn status(command: &mut Command) -> io::Result<ExitStatus> {
    AttendedProcess::start(command)?.wait()
}

/// Runs `command`, the program of the user, to its end with the streams of this process, which
/// stands in for it meanwhile: a request to end goes to the program, and the program decides.
///
/// REQ-CLI-0038
pub(crate) fn stand_in_for(command: &mut Command) -> io::Result<ExitStatus> {
    let mut program = {
        // As above: a signal finds the program in the list or finds no program.
        let mut live = owned();
        let program = command.spawn()?;
        live.program = Some(platform::number_of(&program));
        program
    };
    let ended = platform::wait_for_end(&mut program);
    let mut live = owned();
    live.program = None;
    ended?;
    program.wait()
}

/// Runs `command` to its end without input and returns what it wrote.
pub(crate) fn output(command: &mut Command) -> io::Result<Output> {
    output_up_to(command, &[], u64::MAX)
}

/// Runs `command` to its end with `input` on its standard input and returns what it wrote, at
/// most `limit` bytes of its standard output: past them nobody reads, and the process ends.
pub(crate) fn output_up_to(command: &mut Command, input: &[u8], limit: u64) -> io::Result<Output> {
    let mut run = CapturedRun::start(command, input, limit)?;
    let status = run.process.wait()?;
    run.finish(status)
}

/// Runs `command` without input and returns what it wrote, or nothing when `is_canceled` says so
/// first: the process is then ended.
pub(crate) fn output_unless(
    command: &mut Command,
    is_canceled: impl Fn() -> bool,
) -> io::Result<Option<Output>> {
    let mut run = CapturedRun::start(command, &[], u64::MAX)?;
    loop {
        if let Some(status) = run.process.try_wait()? {
            return run.finish(status).map(Some);
        }
        if is_canceled() {
            run.process.end()?;
            return Ok(None);
        }
        std::thread::sleep(BETWEEN_LOOKS);
    }
}

/// A process whose output is read aside while it runs, so it never waits for a reader.
struct CapturedRun {
    process: AttendedProcess,
    stdout: JoinHandle<io::Result<Vec<u8>>>,
    stderr: JoinHandle<io::Result<Vec<u8>>>,
}

impl CapturedRun {
    fn start(command: &mut Command, input: &[u8], limit: u64) -> io::Result<Self> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut process = AttendedProcess::start(command)?;
        if let Some(mut stdin) = process.child.stdin.take() {
            let input = input.to_vec();
            // A process that ends without reading its input says why with its status.
            std::thread::spawn(move || stdin.write_all(&input));
        }
        let stdout = read_aside(process.child.stdout.take(), limit);
        let stderr = read_aside(process.take_stderr(), u64::MAX);
        Ok(Self { process, stdout, stderr })
    }

    fn finish(self, status: ExitStatus) -> io::Result<Output> {
        Ok(Output { status, stdout: joined(self.stdout)?, stderr: joined(self.stderr)? })
    }
}

fn read_aside(
    stream: Option<impl Read + Send + 'static>,
    limit: u64,
) -> JoinHandle<io::Result<Vec<u8>>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stream) = stream {
            stream.take(limit).read_to_end(&mut bytes)?;
        }
        Ok(bytes)
    })
}

fn joined(reader: JoinHandle<io::Result<Vec<u8>>>) -> io::Result<Vec<u8>> {
    reader.join().unwrap_or_else(|_| Err(io::Error::other("the output was not read")))
}
