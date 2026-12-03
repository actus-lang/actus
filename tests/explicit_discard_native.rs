//! `drop(call);` evaluates a call and releases its result like the drop of a binding
//! (REQ-TYPE-0020). The accepted forms are built and run on every back end that is built in; the
//! release is observed by the output of a `Drop` role and by valgrind when it is installed.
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

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Builds `source` on `backend` and runs it, under valgrind when `valgrind` is set. Returns the
/// standard output and the exit status.
fn build_and_run(label: &str, backend: &str, source: &str, valgrind: bool) -> (String, i32) {
    let root = std::env::temp_dir()
        .join(format!("actus-explicit-discard-{label}-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let binary = root.with_extension("bin");
    fs::write(&input, source).expect("write fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .output()
        .expect("start the build");
    assert!(build.status.success(), "{label} on {backend}: {}", stderr(&build));
    let output = if valgrind {
        Command::new("valgrind")
            .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=all"])
            .arg("--show-leak-kinds=all")
            .arg(&binary)
            .output()
            .expect("start valgrind")
    } else {
        Command::new(&binary).output().expect("run the program")
    };
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(binary);
    (String::from_utf8_lossy(&output.stdout).into_owned(), output.status.code().unwrap_or(-1))
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn backends() -> impl Iterator<Item = &'static str> {
    [LLVM, CRANELIFT].into_iter().flatten()
}

/// The `Drop` role of `Token` prints its value, so the release of a discarded result is seen in
/// the output and in its place relative to the statements around it.
const TOKEN: &str = "struct Token { value: Int, } \
perform Drop for Token { verb drop(ins self: Token) { println(int: self.value); } } \
verb make(dat n: Int) -> Result[Token, Int] { return Result[Token, Int].Ok(Token { value: n, }); } ";

/// REQ-TYPE-0020, BUG-0155
#[test]
fn drop_of_a_call_releases_the_owned_value_of_its_result_at_the_statement() {
    let source = format!(
        "{TOKEN}verb main() -> Int {{ println(int: 1); drop(make(n: dat 7)); println(int: 2); return 0; }}"
    );
    for backend in backends() {
        let (output, status) = build_and_run("token", backend, &source, false);
        assert_eq!((output.as_str(), status), ("1\n7\n2\n", 0), "{backend}");
    }
}

/// REQ-TYPE-0020, BUG-0155
#[test]
fn drop_of_a_call_in_a_loop_releases_every_result_once() {
    let source = format!(
        "{TOKEN}verb main() -> Int {{ for erg i: u32 in 0u32 .. 3u32 {{ drop(make(n: dat i as Int)); }} return 0; }}"
    );
    for backend in backends() {
        let (output, status) = build_and_run("loop", backend, &source, false);
        assert_eq!((output.as_str(), status), ("0\n1\n2\n", 0), "{backend}");
    }
}

/// REQ-TYPE-0020, BUG-0155
#[test]
fn drop_of_a_call_leaves_nothing_behind_for_valgrind() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let source = "struct Holder { erg bytes: Buffer, } \
verb make() -> Result[Holder, Int] { return Result[Holder, Int].Ok(Holder { bytes: Buffer[64], }); } \
verb main() -> Int { drop(make()); drop(make()); drop(Holder { bytes: Buffer[16], }); \
drop(Buffer[8]); return 0; }";
    for backend in backends() {
        let (_, status) = build_and_run("valgrind", backend, source, true);
        assert_eq!(status, 0, "{backend}: valgrind reports a leak or an invalid access");
    }
}

/// REQ-TYPE-0020, BUG-0172
#[test]
fn drop_of_a_result_constructor_releases_its_owned_payload() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let source = "struct Holder { erg bytes: Buffer, } \
verb main() -> Int { drop(Result[Holder, Int].Ok(Holder { bytes: Buffer[4], })); \
drop(Result[Int, Holder].Err(Holder { bytes: Buffer[8], })); \
drop(Option[Holder].Some(Holder { bytes: Buffer[16], })); return 0; }";
    for backend in backends() {
        let (_, status) = build_and_run("constructor-payload", backend, source, true);
        assert_eq!(status, 0, "{backend}: valgrind reports a leak or an invalid access");
    }
}
