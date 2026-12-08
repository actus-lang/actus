//! The result of a verb declared `-> abs` is a view, never an owner (ADR-0021, bug #199). A
//! program that bound it as an owner and dropped it built and freed the caller's buffer twice; it
//! is now rejected before any code is generated. A view read in place is not released, so the
//! buffer it views is still intact afterwards. Both are checked on every back end that is built
//! in, and under valgrind when it is installed.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A number no other call in this test process has used, so tests that run in parallel never
/// share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

fn backends() -> impl Iterator<Item = &'static str> {
    [LLVM, CRANELIFT].into_iter().flatten()
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Builds `source` as an executable on `backend`. Returns the output of the build and the path
/// of the executable, which exists only when the build succeeded.
fn build(label: &str, backend: &str, source: &str) -> (Output, std::path::PathBuf) {
    let root = std::env::temp_dir()
        .join(format!("actus-abs-view-results-{label}-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let binary = root.with_extension("bin");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .output()
        .expect("start the build");
    let _ = fs::remove_file(input);
    (output, binary)
}

/// Runs `binary`, under valgrind when `valgrind` is set, and removes it. Returns the standard
/// output and the exit status.
fn run(binary: &std::path::Path, valgrind: bool) -> (String, i32) {
    let output = if valgrind {
        Command::new("valgrind")
            .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=definite"])
            .arg(binary)
            .output()
            .expect("start valgrind")
    } else {
        Command::new(binary).output().expect("run the program")
    };
    let _ = fs::remove_file(binary);
    (String::from_utf8_lossy(&output.stdout).into_owned(), output.status.code().unwrap_or(-1))
}

const SUB: &str = "verb sub(abs input: Buffer) -> abs Buffer { return input; } ";

/// REQ-VIEW-0059, REQ-OWN-0055, REQ-CLEAN-0063, BUG-0199
#[test]
fn an_abs_result_dropped_as_an_owner_is_rejected_before_code_generation() {
    let source = format!(
        "{SUB}verb main() -> Int {{ erg buffer = Buffer[4]; \
         erg view = sub(input: abs buffer); drop(view); return 0; }}"
    );
    for backend in backends() {
        let (output, binary) = build("erg-drop", backend, &source);
        assert!(!output.status.success(), "{backend}: the build must be rejected");
        assert!(stderr(&output).contains("E1019"), "{backend}: {}", stderr(&output));
        assert!(!binary.exists(), "{backend}: no executable is written");
    }
}

/// REQ-VIEW-0059, REQ-CLEAN-0063, BUG-0199
#[test]
fn an_abs_result_read_in_place_leaves_its_buffer_intact() {
    let source = format!(
        "{SUB}verb main() -> Int {{ erg buffer = Buffer[4]; buffer[0] = 7; \
         println(int: sub(input: abs buffer)[0]); println(int: buffer[0]); \
         println(int: buffer_length(buffer: abs buffer)); return 0; }}"
    );
    for backend in backends() {
        let (output, binary) = build("read-in-place", backend, &source);
        assert!(output.status.success(), "{backend}: {}", stderr(&output));
        let (stdout, status) = run(&binary, false);
        assert_eq!((stdout.as_str(), status), ("7\n7\n4\n", 0), "{backend}");
    }
}

/// REQ-VIEW-0059, REQ-CLEAN-0063, BUG-0199
#[test]
fn an_abs_result_read_in_place_is_released_once_for_valgrind() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let source = format!(
        "{SUB}verb main() -> Int {{ erg buffer = Buffer[4]; buffer[0] = 3; buffer[1] = 3; \
         erg first: u8 = sub(input: abs buffer)[0]; erg second: u8 = buffer[1]; \
         if first == second {{ return 0; }} return 1; }}"
    );
    for backend in backends() {
        let (output, binary) = build("valgrind", backend, &source);
        assert!(output.status.success(), "{backend}: {}", stderr(&output));
        let (_, status) = run(&binary, true);
        assert_eq!(status, 0, "{backend}: valgrind reports a leak or an invalid access");
    }
}
