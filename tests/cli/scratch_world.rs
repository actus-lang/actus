//! A directory in which a test runs the compiler, with stand-ins for the programs that it starts
//! (ADR-0155).
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::executable_script::write_script;

/// Fails a test whose event never comes; it decides no result.
pub const LIMIT: Duration = Duration::from_secs(60);
pub const SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
/// Says through the pipe `started` that it runs, and waits for an end that nobody sends.
pub const STAND: &str = "exec 3> \"$STARTED\"\necho $$ >&3\nexec cat \"$NEVER\"\n";

pub struct World {
    pub root: PathBuf,
}

impl World {
    pub fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("actus-scratch-{label}-{}-{number}", std::process::id());
        let world = Self { root: std::env::temp_dir().join(name) };
        for directory in ["tmp", "out", "bin"] {
            fs::create_dir_all(world.root.join(directory)).expect("a directory");
        }
        for pipe in ["started", "never"] {
            let made = Command::new("mkfifo").arg(world.root.join(pipe)).status();
            assert!(made.expect("mkfifo").success());
        }
        world
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        fs::write(&path, text).expect("a file");
        path
    }

    /// A program that returns `status`.
    pub fn source(&self, name: &str, status: i32) -> PathBuf {
        self.write(name, &format!("verb main() -> Int {{ return {status}; }}\n"))
    }

    pub fn script(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        write_script(&path, &format!("#!/bin/sh\n{text}"));
        path
    }

    /// A linker that makes a program which only says that it runs, and waits.
    pub fn linker_of_a_waiting_program(&self) -> PathBuf {
        self.linker_of(STAND)
    }

    /// A linker that makes a program which is the script `program`.
    pub fn linker_of(&self, program: &str) -> PathBuf {
        let program = self.script("bin/waiting", program);
        let text = format!(
            "while [ $# -gt 0 ]; do [ \"$1\" = -o ] && out=\"$2\"; shift; done\ncp '{}' \"$out\"\n",
            program.display()
        );
        self.script("bin/linker", &text)
    }

    pub fn actus(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_actus"));
        command
            .args(arguments)
            .current_dir(&self.root)
            .env("TMPDIR", self.path("tmp"))
            .env("STARTED", self.path("started"))
            .env("NEVER", self.path("never"))
            .env("COMPILER", env!("CARGO_BIN_EXE_actus"))
            .env_remove("ACTUS_LINKER")
            .env_remove("ACTUS_TEST_KEEP_ARTIFACTS")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: `signal` may be called between the start of a process and its program. The
        // signals have their default action, whatever the runner of the tests ignores.
        unsafe {
            command.pre_exec(|| {
                for signal in SIGNALS {
                    libc::signal(signal, libc::SIG_DFL);
                }
                Ok(())
            });
        }
        command
    }

    pub fn succeeds(&self, command: &mut Command) -> Output {
        let output = command.output().expect("the compiler");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        output
    }

    pub fn names(&self, directory: &str) -> BTreeSet<String> {
        let entries = fs::read_dir(self.path(directory)).expect("a directory");
        entries
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect()
    }

    pub fn assert_nothing_is_left(&self) {
        assert_eq!(self.names("tmp"), BTreeSet::new());
    }

    /// Starts `command` and waits until its stand-in runs.
    pub fn start(&self, command: &mut Command) -> Started {
        self.attach(command.spawn().expect("the compiler"))
    }

    /// Waits until the stand-in of `child` runs.
    pub fn attach(&self, child: Child) -> Started {
        let started = self.path("started");
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(File::open(started).expect("the pipe"));
            let mut line = String::new();
            reader.read_line(&mut line).expect("the number of the stand-in");
            let _ = sender.send((line, reader));
        });
        let (line, pipe) = receiver.recv_timeout(LIMIT).expect("the stand-in runs");
        let number = line.trim().parse().expect("a number");
        Started { child, stand_in: StandIn { number, pipe } }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A command whose stand-in runs.
pub struct Started {
    pub child: Child,
    pub stand_in: StandIn,
}

/// A program that waits in the place of another one, and holds its end of `pipe` until it ends.
pub struct StandIn {
    pub number: libc::pid_t,
    pub pipe: BufReader<File>,
}

impl Started {
    /// Sends `signal` to the command alone and returns the signal that it ended by.
    pub fn stop(&mut self, signal: libc::c_int) -> Option<i32> {
        let command = libc::pid_t::try_from(self.child.id()).expect("a number");
        // SAFETY: the child has not been waited for, so the number is still its own.
        unsafe { libc::kill(command, signal) };
        self.child.wait().expect("the end of the command").signal()
    }
}

impl StandIn {
    /// Waits until the stand-in has ended: the system then closes its end of the pipe.
    pub fn assert_it_has_ended(self) {
        let (sender, receiver) = mpsc::channel();
        let Self { number, mut pipe } = self;
        std::thread::spawn(move || {
            let _ = sender.send(pipe.read_to_end(&mut Vec::new()));
        });
        let ended = receiver.recv_timeout(LIMIT);
        if ended.is_err() {
            end(number);
        }
        ended.expect("the stand-in has ended").expect("the pipe");
    }
}

/// Ends a stand-in that still holds its pipe, so the number is still its own.
pub fn end(stand_in: libc::pid_t) {
    // SAFETY: see above.
    unsafe { libc::kill(stand_in, libc::SIGKILL) };
}

pub fn status_of(program: &Path) -> Option<i32> {
    Command::new(program).status().expect("the program").code()
}

pub fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}
