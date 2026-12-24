//! What a command makes for itself lies in directories of its own and goes with the command,
//! also when a signal ends it, and a build puts its result in place as a whole (ADR-0155).
//!
//! No test waits for a time to pass: a stand-in for the linker, for `curl` or for a program says
//! through a named pipe that it runs, and the end of that pipe says that it has ended.
#![cfg(unix)]

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// Fails a test whose event never comes; it decides no result.
const LIMIT: Duration = Duration::from_secs(60);
const SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];
/// Says through the pipe `started` that it runs, and waits for an end that nobody sends.
const STAND: &str = "exec 3> \"$STARTED\"\necho $$ >&3\nexec cat \"$NEVER\"\n";

struct World {
    root: PathBuf,
}

impl World {
    fn new(label: &str) -> Self {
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

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        fs::write(&path, text).expect("a file");
        path
    }

    /// A program that returns `status`.
    fn source(&self, name: &str, status: i32) -> PathBuf {
        self.write(name, &format!("verb main() -> Int {{ return {status}; }}\n"))
    }

    fn script(&self, name: &str, text: &str) -> PathBuf {
        let path = self.write(name, &format!("#!/bin/sh\n{text}"));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
        path
    }

    /// A linker that makes a program which only says that it runs, and waits.
    fn linker_of_a_waiting_program(&self) -> PathBuf {
        let program = self.script("bin/waiting", STAND);
        let text = format!(
            "while [ $# -gt 0 ]; do [ \"$1\" = -o ] && out=\"$2\"; shift; done\ncp '{}' \"$out\"\n",
            program.display()
        );
        self.script("bin/linker", &text)
    }

    fn actus(&self, arguments: &[&str]) -> Command {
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

    fn succeeds(&self, command: &mut Command) -> Output {
        let output = command.output().expect("the compiler");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        output
    }

    fn names(&self, directory: &str) -> BTreeSet<String> {
        let entries = fs::read_dir(self.path(directory)).expect("a directory");
        entries
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect()
    }

    fn assert_nothing_is_left(&self) {
        assert_eq!(self.names("tmp"), BTreeSet::new());
    }

    /// Starts `command` and waits until its stand-in runs.
    fn start(&self, command: &mut Command) -> Started {
        self.attach(command.spawn().expect("the compiler"))
    }

    /// Waits until the stand-in of `child` runs.
    fn attach(&self, child: Child) -> Started {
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
struct Started {
    child: Child,
    stand_in: StandIn,
}

/// A program that waits in the place of another one, and holds its end of `pipe` until it ends.
struct StandIn {
    number: libc::pid_t,
    pipe: BufReader<File>,
}

impl Started {
    /// Sends `signal` to the command alone and returns the signal that it ended by.
    fn stop(&mut self, signal: libc::c_int) -> Option<i32> {
        let command = libc::pid_t::try_from(self.child.id()).expect("a number");
        // SAFETY: the child has not been waited for, so the number is still its own.
        unsafe { libc::kill(command, signal) };
        self.child.wait().expect("the end of the command").signal()
    }
}

impl StandIn {
    /// Waits until the stand-in has ended: the system then closes its end of the pipe.
    fn assert_it_has_ended(self) {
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
fn end(stand_in: libc::pid_t) {
    // SAFETY: see above.
    unsafe { libc::kill(stand_in, libc::SIGKILL) };
}

fn status_of(program: &Path) -> Option<i32> {
    Command::new(program).status().expect("the program").code()
}

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// GitHub issue #321: `app.zero` and `app.three` shared the object and the sidecars. The linker
/// of the first build runs the second one to its end, so the order is the same every time.
///
/// REQ-CLI-0035, REQ-CLI-0036, REQ-CLI-0037
#[test]
fn two_builds_at_once_write_their_own_programs() {
    let world = World::new("two-builds");
    let zero = world.source("zero.act", 0);
    let three = world.source("three.act", 3);
    let linker = world.script(
        "bin/linker",
        "if [ -n \"$SECOND\" ]; then source=\"$SECOND\"; unset SECOND\n\
         \"$COMPILER\" build \"$source\" --emit exe -o out/app.three >&2 || exit 9; fi\n\
         exec cc \"$@\"\n",
    );
    let zero = zero.to_string_lossy();
    let mut build = world.actus(&["build", &zero, "--emit", "exe", "-o", "out/app.zero"]);
    world.succeeds(build.env("ACTUS_LINKER", linker).env("SECOND", three));
    assert_eq!(status_of(&world.path("out/app.zero")), Some(0));
    assert_eq!(status_of(&world.path("out/app.three")), Some(3));
    let written = [
        "app.three",
        "app.three.actmeta",
        "app.three.symbols",
        "app.zero",
        "app.zero.actmeta",
        "app.zero.symbols",
    ];
    assert_eq!(world.names("out"), names(&written));
}

/// The files of `directory` with what they hold.
fn contents(directory: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let entries = fs::read_dir(directory).expect("a directory");
    let mut files: Vec<_> = entries
        .map(|entry| entry.expect("an entry").path())
        .map(|path| (path.clone(), fs::read(&path).unwrap_or_default()))
        .collect();
    files.sort();
    files
}

/// REQ-CLI-0035, REQ-CLI-0036
#[test]
fn a_build_that_does_not_finish_leaves_the_earlier_result() {
    let world = World::new("unfinished");
    let source = world.source("app.act", 4);
    let source = source.to_string_lossy();
    let arguments = ["build", &source, "--emit", "exe", "-o", "out/app"];
    world.succeeds(&mut world.actus(&arguments));
    let before = contents(&world.path("out"));
    assert_eq!(before.len(), 3);
    let failing = world.script("bin/failing", "exit 1\n");
    let failed = world.actus(&arguments).env("ACTUS_LINKER", failing).output().expect("a build");
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(contents(&world.path("out")), before);
    let waiting = world.script("bin/waiting", STAND);
    for signal in SIGNALS {
        let mut started = world.start(world.actus(&arguments).env("ACTUS_LINKER", &waiting));
        assert_eq!(started.stop(signal), Some(signal));
        assert_eq!(contents(&world.path("out")), before, "signal {signal}");
        started.stand_in.assert_it_has_ended();
    }
    world.assert_nothing_is_left();
}

/// GitHub issue #322.
/// REQ-CLI-0035
#[test]
fn a_run_leaves_no_file() {
    let world = World::new("run");
    for status in [0, 3] {
        let source = world.source("app.act", status);
        let run = world.actus(&["run", &source.to_string_lossy()]).output().expect("a run");
        assert_eq!(run.status.code(), Some(status));
        world.assert_nothing_is_left();
    }
    let source = world.source("app.act", 0);
    let linker = world.linker_of_a_waiting_program();
    for signal in SIGNALS {
        let mut run = world.actus(&["run", &source.to_string_lossy()]);
        // Nobody reads these streams; the program holds them as long as it runs.
        run.stdout(Stdio::null()).stderr(Stdio::null()).env("ACTUS_LINKER", &linker);
        let mut started = world.start(&mut run);
        assert_eq!(started.stop(signal), Some(signal));
        world.assert_nothing_is_left();
        end(started.stand_in.number);
    }
}

/// REQ-CLI-0035
#[test]
fn a_stopped_test_run_ends_its_test_and_leaves_no_file() {
    let world = World::new("test");
    world.write(
        "Actus.toml",
        "[package]\nname = \"waiting\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    );
    world.write("src/main.act", "verb main() -> Int { return 0; }\n");
    world.write("tests/waiting.act", "meta test verb waits() -> Int { return 0; }\n");
    let linker = world.linker_of_a_waiting_program();
    for signal in SIGNALS {
        let mut test = world.actus(&["test"]);
        let mut started = world.start(test.env("ACTUS_LINKER", &linker));
        assert_eq!(started.stop(signal), Some(signal));
        world.assert_nothing_is_left();
        started.stand_in.assert_it_has_ended();
    }
}

/// GitHub issue #322: the token is in no file while `curl` runs, and not on its command line.
///
/// REQ-PKG-0080, REQ-CLI-0035
#[test]
fn a_registry_request_writes_its_token_to_no_file() {
    let world = World::new("token");
    let curl = "input=$(cat)\necho \"$*\" >> arguments\n\
        case \"$input\" in *config.json*)\n\
        echo '{\"compiler\":\"0.5.1\",\"dl\":\"https://registry.test/{owner}/{name}/{version}.tar\",\"service\":\"https://service.test\"}'\n\
        printf 200; exit 0 ;; esac\n\
        printf '%s' \"$input\" > input\n";
    world.script("bin/curl", &format!("{curl}{STAND}"));
    world.write(
        "home/credentials.toml",
        "[\"https://registry.test\"]\ntoken = \"actus_TOKEN\"\nlogin = \"user\"\naccount_id = 42\nexpires_at = \"2099-01-01T00:00:00.000Z\"\n",
    );
    let path =
        format!("{}:{}", world.path("bin").display(), std::env::var("PATH").unwrap_or_default());
    for signal in SIGNALS {
        let mut logout = world.actus(&["logout", "--registry", "https://registry.test"]);
        logout.env("PATH", &path).env("ACTUS_HOME", world.path("home"));
        let mut started = world.start(&mut logout);
        world.assert_nothing_is_left();
        assert_eq!(started.stop(signal), Some(signal));
        world.assert_nothing_is_left();
        started.stand_in.assert_it_has_ended();
    }
    let input = fs::read_to_string(world.path("input")).expect("the input of curl");
    assert!(input.contains("header = \"Authorization: Bearer actus_TOKEN\""), "{input}");
    let arguments = fs::read_to_string(world.path("arguments")).expect("the arguments of curl");
    assert!(!arguments.contains("actus_TOKEN"), "{arguments}");
}

fn send(input: &mut ChildStdin, message: &str) {
    write!(input, "Content-Length: {}\r\n\r\n{message}", message.len()).expect("a message");
    input.flush().expect("a message");
}

/// The editor cancels a run: the program ends, not only the compiler around it.
///
/// REQ-CLI-0035
#[test]
fn a_run_that_the_editor_cancels_ends_its_program() {
    let world = World::new("editor");
    let source = world.source("app.act", 0);
    let linker = world.linker_of_a_waiting_program();
    let mut server = world.actus(&["lsp"]);
    server.stdin(Stdio::piped()).env("ACTUS_LINKER", linker);
    // The requests are written before the program is waited for.
    let mut child = server.spawn().expect("the server");
    let mut input = child.stdin.take().expect("the input of the server");
    let uri = format!("file://{}", source.display());
    let text = fs::read_to_string(&source).expect("the source").replace('\n', "\\n");
    send(&mut input, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#);
    send(
        &mut input,
        &format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","version":1,"text":"{text}"}}}}}}"#
        ),
    );
    send(
        &mut input,
        &format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"actus/run","params":{{"textDocument":{{"uri":"{uri}","version":1}}}}}}"#
        ),
    );
    let Started { child: server, stand_in } = world.attach(child);
    send(&mut input, r#"{"jsonrpc":"2.0","method":"$/cancelRequest","params":{"id":2}}"#);
    stand_in.assert_it_has_ended();
    send(&mut input, r#"{"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}"#);
    send(&mut input, r#"{"jsonrpc":"2.0","method":"exit","params":null}"#);
    drop(input);
    let output = server.wait_with_output().expect("the server");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    world.assert_nothing_is_left();
}

/// REQ-CLI-0037
#[test]
fn an_output_has_a_name_and_sidecars_of_its_own() {
    let world = World::new("names");
    for (name, status) in [("prog.v1.act", 1), ("prog.v2.act", 2)] {
        let source = world.source(name, status);
        let built = world.succeeds(&mut world.actus(&[
            "build",
            &source.to_string_lossy(),
            "--emit",
            "exe",
        ]));
        let text = String::from_utf8_lossy(&built.stdout).into_owned();
        let path = text.split('`').nth(1).expect("the path of the program").to_owned();
        assert!(path.ends_with(&name.replace(".act", ".bin")), "{path}");
        assert_eq!(status_of(&world.root.join(path)), Some(status));
    }
    let source = world.source("app.act", 5);
    let source = source.to_string_lossy();
    world.succeeds(&mut world.actus(&["build", &source, "--emit", "exe", "-o", "out/a.symbols"]));
    assert_eq!(status_of(&world.path("out/a.symbols")), Some(5));
    let written = ["a.symbols", "a.symbols.actmeta", "a.symbols.symbols"];
    assert_eq!(world.names("out"), names(&written));
}
