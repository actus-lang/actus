//! The native form of `raw_slice(buffer: abs b, start: s, length: n)` (ADR-0146, bug #161)
//! runs on every back end that is built in. A view reads the bytes of its buffer from `start`,
//! its length is its own, a view of a view and a view returned by a verb read the same buffer,
//! a view outside the buffer traps like `buffer[i]`, and nothing leaks or is freed twice under
//! valgrind, which is used when it is installed.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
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

fn backends() -> impl Iterator<Item = &'static str> {
    [LLVM, CRANELIFT].into_iter().flatten()
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// What one run of a program printed and returned.
struct Run {
    stdout: String,
    stderr: String,
    code: i32,
}

/// Builds `source` on `backend` and runs it, under valgrind when `valgrind` is set; valgrind
/// exits with 99 when it finds a definite leak or an invalid access.
fn build_and_run(label: &str, backend: &str, source: &str, valgrind: bool) -> Run {
    let root =
        std::env::temp_dir().join(format!("actus-raw-slice-{label}-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let binary = root.with_extension("bin");
    fs::write(&input, source).expect("write fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .output()
        .expect("start the build");
    let _ = fs::remove_file(&input);
    assert!(build.status.success(), "{label} on {backend}: {}", text(&build.stderr));
    let output: Output = if valgrind {
        Command::new("valgrind")
            .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=definite"])
            .arg(&binary)
            .output()
            .expect("start valgrind")
    } else {
        Command::new(&binary).output().expect("run the program")
    };
    let _ = fs::remove_file(&binary);
    Run {
        stdout: text(&output.stdout),
        stderr: text(&output.stderr),
        code: output.status.code().unwrap_or(-1),
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Checks that `body`, the statements of a `main` that returns 0, prints `expected` on every
/// back end.
fn assert_prints(label: &str, declarations: &str, body: &str, expected: &str) {
    let source = format!("{declarations}verb main() -> Int {{ {body} return 0; }}\n");
    for backend in backends() {
        let run = build_and_run(label, backend, &source, false);
        assert_eq!((run.stdout.as_str(), run.code), (expected, 0), "{label} on {backend}");
    }
}

/// A buffer of five bytes 10, 11, 12, 13, 14.
const FILLED: &str = "erg bytes = Buffer[5]; bytes[0] = 10; bytes[1] = 11; bytes[2] = 12; \
                      bytes[3] = 13; bytes[4] = 14;";

/// REQ-VIEW-0096, REQ-CG-0021, BUG-0161
#[test]
fn a_view_reads_the_bytes_of_its_buffer_from_its_start() {
    let body = format!(
        "{FILLED} abs view = ref raw_slice(buffer: abs bytes, start: 1, length: 3); \
         println(int: view[0]); println(int: view[1]); println(int: view[2]);"
    );
    assert_prints("read", "", &body, "11\n12\n13\n");
}

/// REQ-VIEW-0096, BUG-0161
#[test]
fn the_length_of_a_view_is_its_own_length() {
    let body = format!(
        "{FILLED} abs view = ref raw_slice(buffer: abs bytes, start: 2, length: 2); \
         println(int: buffer_length(buffer: abs view)); \
         println(int: buffer_length(buffer: abs bytes));"
    );
    assert_prints("length", "", &body, "2\n5\n");
}

/// REQ-VIEW-0096, REQ-VIEW-0092, BUG-0161
#[test]
fn a_view_of_a_view_reads_the_same_buffer() {
    let body = format!(
        "{FILLED} abs outer = ref raw_slice(buffer: abs bytes, start: 1, length: 4); \
         abs inner = ref raw_slice(buffer: abs outer, start: 2, length: 2); \
         println(int: inner[0]); println(int: inner[1]); \
         println(int: buffer_length(buffer: abs inner));"
    );
    assert_prints("nested", "", &body, "13\n14\n2\n");
}

/// REQ-CG-0021, REQ-VIEW-0093, BUG-0161
#[test]
fn a_verb_returns_a_view_of_its_parameter_into_the_slot_of_its_caller() {
    let tail = "verb tail(abs input: Buffer) -> abs Buffer { \
                return raw_slice(buffer: abs input, start: 3, length: 2); } ";
    let body = format!(
        "{FILLED} abs end = ref tail(input: abs bytes); \
         println(int: end[0]); println(int: end[1]); println(int: buffer_length(buffer: abs end));"
    );
    assert_prints("returned", tail, &body, "13\n14\n2\n");
}

/// REQ-CG-0021, REQ-VIEW-0057
#[test]
fn a_verb_that_returns_its_parameter_copies_the_header_into_the_slot() {
    let same = "verb same(abs input: Buffer) -> abs Buffer { return input; } \
                verb tail(abs input: Buffer) -> abs Buffer { \
                return raw_slice(buffer: abs input, start: 3, length: 2); } ";
    let body = format!(
        "{FILLED} abs whole = ref same(input: abs bytes); \
         abs part = ref tail(input: abs whole); abs end = ref same(input: abs part); \
         println(int: whole[4]); println(int: buffer_length(buffer: abs whole)); \
         println(int: end[1]); println(int: buffer_length(buffer: abs end));"
    );
    assert_prints("header-copy", same, &body, "14\n5\n14\n2\n");
}

/// REQ-VIEW-0095, BUG-0161
#[test]
fn a_view_of_length_zero_is_valid_also_at_the_end_of_the_buffer() {
    let body = format!(
        "{FILLED} abs empty = ref raw_slice(buffer: abs bytes, start: 5, length: 0); \
         abs first = ref raw_slice(buffer: abs bytes, start: 0, length: 0); \
         println(int: buffer_length(buffer: abs empty)); \
         println(int: buffer_length(buffer: abs first));"
    );
    assert_prints("empty", "", &body, "0\n0\n");
}

/// REQ-VIEW-0092, REQ-CLEAN-0063, BUG-0161
#[test]
fn the_buffer_grows_and_is_dropped_after_the_scope_of_its_view() {
    let body = format!(
        "{FILLED} {{ abs view = ref raw_slice(buffer: abs bytes, start: 0, length: 2); \
         println(int: view[1]); }} append(handle: ins bytes, byte: 15); \
         println(int: bytes[5]); println(int: buffer_length(buffer: abs bytes)); drop(bytes);"
    );
    assert_prints("after-scope", "", &body, "11\n15\n6\n");
}

/// REQ-VIEW-0095, BUG-0161
#[test]
fn a_view_outside_the_buffer_traps_like_an_index_outside_it() {
    let index = format!("verb main() -> Int {{ {FILLED} println(int: bytes[5]); return 0; }}\n");
    let views = [
        ("past-end", "start: 3, length: 3"),
        ("negative-start", "start: 0 - 1, length: 1"),
        ("negative-length", "start: 1, length: 0 - 1"),
        ("start-past-end", "start: 6, length: 0"),
    ];
    for backend in backends() {
        let expected = build_and_run("index-trap", backend, &index, false);
        assert_ne!(expected.code, 0, "{backend}: the index trap must fail");
        let message = expected.stderr.lines().next().unwrap_or_default().to_owned();
        let message = message.split(" at ").next().unwrap_or_default().to_owned();
        assert!(message.contains("index out of bounds"), "{backend}: {}", expected.stderr);
        for (label, bounds) in views {
            let source = format!(
                "verb main() -> Int {{ {FILLED} \
                 abs view = ref raw_slice(buffer: abs bytes, {bounds}); \
                 println(int: buffer_length(buffer: abs view)); return 0; }}\n"
            );
            let run = build_and_run(label, backend, &source, false);
            assert_eq!(run.code, expected.code, "{label} on {backend}: {}", run.stderr);
            assert!(run.stderr.starts_with(&message), "{label} on {backend}: {}", run.stderr);
            assert_eq!(run.stdout, "", "{label} on {backend}: the view is never made");
        }
    }
}

/// REQ-CG-0021, REQ-CLEAN-0063, BUG-0161
#[test]
fn views_have_no_leak_and_no_invalid_access_under_valgrind() {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let source = format!(
        "verb first(abs input: Buffer) -> abs Buffer {{ \
         return raw_slice(buffer: abs input, start: 0, length: 1); }} \
         verb main() -> Int {{ {FILLED} erg index = 0; \
         loop {{ if index == 3 {{ break; }} \
         abs view = ref raw_slice(buffer: abs bytes, start: index, length: 2); \
         abs head = ref first(input: abs view); \
         println(int: view[1]); println(int: head[0]); \
         index = index + 1; }} drop(bytes); return 0; }}\n"
    );
    for backend in backends() {
        let run = build_and_run("valgrind", backend, &source, true);
        assert_eq!(run.stdout, "11\n10\n12\n11\n13\n12\n", "{backend}");
        assert_eq!(run.code, 0, "{backend}: valgrind reports an error: {}", run.stderr);
    }
}
