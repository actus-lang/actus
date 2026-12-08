//! A `case` guard only reads (ADR-0016): a guard that fails returns what it
//! read and the next pattern receives the subject unconsumed. Each program runs
//! on every back end that is built in, under valgrind when it is installed, so
//! a payload that is released twice or not at all fails.
#![cfg(unix)]

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

/// A number no other call in this test process has used, so tests that run in parallel never
/// share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Builds `source` on every back end that is built in and runs it under valgrind, which exits
/// with 99 on a definite leak or an invalid access, and checks that it prints `expected` and
/// exits with 0. Without valgrind the test reports that it did not run.
fn assert_clean_run(label: &str, source: &str, expected: &str) {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-case-guard-{label}-{backend}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, source).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        let _ = fs::remove_file(&input);
        assert!(
            build.status.success(),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = Command::new("valgrind")
            .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=definite"])
            .arg(&binary)
            .output()
            .expect("start valgrind");
        let _ = fs::remove_file(&binary);
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{label} on {backend}");
        assert_eq!(
            output.status.code(),
            Some(0),
            "{label} on {backend}: valgrind reports an error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

/// REQ-OWN-0012
#[test]
fn a_failed_guard_leaves_the_payload_and_what_it_read_to_the_next_pattern() {
    let source = "enum Holder { Full(Buffer), Empty, }\n\
        verb big(abs b: Buffer) -> Bool { return buffer_length(buffer: abs b) > 2; }\n\
        verb consume(dat held: Buffer) { println(int: buffer_length(buffer: abs held)); drop(held); }\n\
        verb pick(dat h: Holder, dat extra: Buffer) { case dat h {\n\
        Holder.Full(b) if big(b: abs extra) => { println(int: 100); drop(b); drop(extra); },\n\
        Holder.Full(b) if big(b: abs b) => { println(int: 200); drop(b); drop(extra); },\n\
        Holder.Full(b) => { consume(held: dat b); drop(extra); },\n\
        Holder.Empty => { println(int: 0); drop(extra); }, }; }\n\
        verb main() -> Int {\n\
        erg one: Buffer = Buffer[1]; pick(h: Holder.Full(Buffer[1]), extra: dat one);\n\
        erg two: Buffer = Buffer[1]; pick(h: Holder.Full(Buffer[5]), extra: dat two);\n\
        erg three: Buffer = Buffer[3]; pick(h: Holder.Full(Buffer[1]), extra: dat three);\n\
        erg four: Buffer = Buffer[1]; pick(h: Holder.Empty, extra: dat four);\n\
        return 0; }\n";
    assert_clean_run("failed-guard", source, "1\n200\n100\n0\n");
}
