//! `actus run` stands in for the program that it runs: whoever asks the command to end asks the
//! program, and the command ends as the program did, after it, and leaves no file (ADR-0155).
//!
//! No test waits for a time to pass: the program says through a named pipe that it runs.
#![cfg(unix)]

#[path = "support/executable_script.rs"]
mod executable_script;
#[path = "cli/scratch_world.rs"]
mod scratch_world;

use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};
use std::sync::mpsc;

use scratch_world::{LIMIT, SIGNALS, STAND, Started, World, end};

/// `actus run` of a program that is the script `program`.
fn run_of(world: &World, program: &str) -> Command {
    let source = world.source("app.act", 0);
    let linker = world.linker_of(program);
    let mut run = world.actus(&["run", &source.to_string_lossy()]);
    run.stdout(Stdio::null()).env("ACTUS_LINKER", linker);
    run
}

fn send(process: libc::pid_t, signal: libc::c_int) {
    // SAFETY: every caller names a process that has not been waited for, or a group with one.
    assert_eq!(unsafe { libc::kill(process, signal) }, 0);
}

fn number_of(started: &Started) -> libc::pid_t {
    libc::pid_t::try_from(started.child.id()).expect("a number")
}

/// The signal that ended the command, its status, and what it wrote to stderr, which the program
/// has too: both have ended when it is closed.
fn end_of(started: &mut Started) -> (Option<i32>, Option<i32>, String) {
    let mut stderr = started.child.stderr.take().expect("the errors of the command");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut errors = String::new();
        let _ = sender.send(stderr.read_to_string(&mut errors).map(|_| errors));
    });
    let errors = receiver.recv_timeout(LIMIT);
    if errors.is_err() {
        end(started.stand_in.number);
    }
    let errors = errors.expect("the program has ended").expect("the errors of the command");
    let status = started.child.wait().expect("the end of the command");
    (status.signal(), status.code(), errors)
}

/// GitHub issue #349: the command ended alone, and the program ran on.
///
/// REQ-CLI-0038, REQ-CLI-0035
#[test]
fn a_request_to_end_reaches_the_program() {
    let world = World::new("run-ends");
    for signal in [libc::SIGTERM, libc::SIGHUP] {
        let mut started = world.start(&mut run_of(&world, STAND));
        send(number_of(&started), signal);
        let (ended_by, _, errors) = end_of(&mut started);
        assert_eq!(ended_by, Some(signal));
        assert!(errors.ends_with(&format!("process ended by signal {signal}\n")), "{errors}");
        world.assert_nothing_is_left();
        started.stand_in.assert_it_has_ended();
    }
}

/// The program answers the request itself and ends with a status of its own: the command waits for
/// it and has its status. The process that the script waits for says that all runs: an older shell
/// loses a signal that arrives while it starts a process.
///
/// REQ-CLI-0038
#[test]
fn the_command_waits_for_a_program_that_goes_on() {
    let world = World::new("run-goes-on");
    let answers = "exec 3> \"$STARTED\"\n\
        trap 'kill $! 2> /dev/null; exit 5' TERM\n\
        sh -c 'echo \"$1\" >&3; exec cat \"$NEVER\" 3>&-' sh $$ &\nwait $!\n";
    let mut started = world.start(&mut run_of(&world, answers));
    send(number_of(&started), libc::SIGTERM);
    let (ended_by, status, errors) = end_of(&mut started);
    assert_eq!((ended_by, status), (None, Some(5)), "{errors}");
    assert!(errors.ends_with("process exited with status 5\n"), "{errors}");
    world.assert_nothing_is_left();
}

/// The terminal gives an interrupt to the command and to the program. The command does not end
/// before the program, also when the interrupt reaches the command alone.
///
/// REQ-CLI-0038
#[test]
fn an_interrupt_ends_the_command_with_its_program() {
    let world = World::new("run-interrupt");
    let mut started = world.start(run_of(&world, STAND).process_group(0));
    send(-number_of(&started), libc::SIGINT);
    assert_eq!(end_of(&mut started).0, Some(libc::SIGINT));
    world.assert_nothing_is_left();
    started.stand_in.assert_it_has_ended();

    let mut started = world.start(&mut run_of(&world, STAND));
    send(number_of(&started), libc::SIGINT);
    send(started.stand_in.number, libc::SIGTERM);
    assert_eq!(end_of(&mut started).0, Some(libc::SIGTERM));
    world.assert_nothing_is_left();
}

/// The command answers a signal aside, so it may do that only after the end of the program. The
/// signal arrived while the program ran and was the program's: here the command is stopped until
/// the program has ended, and goes on with both before it.
///
/// REQ-CLI-0038
#[test]
fn a_signal_that_is_answered_after_the_program_does_not_end_the_command() {
    let world = World::new("run-late-answer");
    let program = "exec 3> \"$STARTED\"\necho $$ >&3\nread line < \"$NEVER\"\nexit 5\n";
    for signal in SIGNALS {
        let started = world.start(&mut run_of(&world, program));
        let command = number_of(&started);
        send(command, libc::SIGSTOP);
        send(command, signal);
        std::fs::write(world.path("never"), "end\n").expect("the pipe");
        started.stand_in.assert_it_has_ended();
        send(command, libc::SIGCONT);
        let output = started.child.wait_with_output().expect("the end of the command");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!((output.status.signal(), output.status.code()), (None, Some(5)), "{errors}");
        world.assert_nothing_is_left();
    }
}

/// A program that a fault or another process ends by a signal ends the command by that signal.
///
/// REQ-CLI-0038
#[test]
fn the_command_ends_by_the_signal_that_ended_the_program() {
    let world = World::new("run-fault");
    for signal in [libc::SIGUSR1, libc::SIGKILL] {
        let mut started = world.start(&mut run_of(&world, STAND));
        send(started.stand_in.number, signal);
        let (ended_by, _, errors) = end_of(&mut started);
        assert_eq!(ended_by, Some(signal));
        assert!(errors.ends_with(&format!("process ended by signal {signal}\n")), "{errors}");
        world.assert_nothing_is_left();
    }
}

/// `nohup actus run`: what is ignored at the start stays ignored, by the command and by the program.
///
/// REQ-CLI-0038
#[test]
fn a_run_that_ignores_the_end_of_the_terminal_goes_on() {
    let world = World::new("run-nohup");
    let mut run = run_of(&world, STAND);
    // SAFETY: `signal` may be called between the start of a process and its program.
    unsafe {
        run.pre_exec(|| {
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            Ok(())
        });
    }
    let mut started = world.start(&mut run);
    send(number_of(&started), libc::SIGHUP);
    send(started.stand_in.number, libc::SIGHUP);
    send(number_of(&started), libc::SIGTERM);
    assert_eq!(end_of(&mut started).0, Some(libc::SIGTERM));
    world.assert_nothing_is_left();
    started.stand_in.assert_it_has_ended();
}

/// A signal that arrives while the program is built ends the command as it ends a build.
///
/// REQ-CLI-0035
#[test]
fn a_signal_before_the_program_runs_ends_the_command() {
    let world = World::new("run-build");
    let source = world.source("app.act", 0);
    let linker = world.script("bin/linker", STAND);
    for signal in SIGNALS {
        let mut run = world.actus(&["run", &source.to_string_lossy()]);
        let mut started = world.start(run.env("ACTUS_LINKER", &linker));
        assert_eq!(started.stop(signal), Some(signal));
        world.assert_nothing_is_left();
        started.stand_in.assert_it_has_ended();
    }
}
