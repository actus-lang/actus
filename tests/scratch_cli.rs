//! What a command makes for itself lies in directories of its own and goes with the command,
//! also when a signal ends it, and a build puts its result in place as a whole (ADR-0155).
//!
//! No test waits for a time to pass: a stand-in for the linker, for `curl` or for a program says
//! through a named pipe that it runs, and the end of that pipe says that it has ended.
#![cfg(unix)]

#[path = "support/executable_script.rs"]
mod executable_script;
#[path = "cli/scratch_world.rs"]
mod scratch_world;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Stdio};

use scratch_world::{SIGNALS, STAND, Started, World, names, status_of};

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
