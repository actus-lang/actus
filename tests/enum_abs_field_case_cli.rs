//! A `case` whose subject is an `abs` field of enum type reads the enum through
//! the address the field holds (bug #134). Each program is built and run on
//! every back end that is built in, for the discriminant and for a payload.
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

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` on `backend` and returns the exit status of the program.
fn run(label: &str, backend: &str, source: &str) -> Option<i32> {
    let root = std::env::temp_dir()
        .join(format!("actus-enum-abs-field-case-{label}-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let binary = root.with_extension("bin");
    fs::write(&input, source).expect("write fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .output()
        .expect("start the build");
    assert!(
        build.status.success(),
        "{label} on {backend}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let status = Command::new(&binary).status().expect("run the program");
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(binary);
    status.code()
}

/// Runs `source` on every back end that is built in and checks the exit code.
fn assert_exit_code(label: &str, source: &str, expected: i32) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(run(label, backend, source), Some(expected), "{label} on {backend}");
        ran += 1;
    }
    assert!(ran > 0 || cfg!(not(any(feature = "llvm", feature = "cranelift"))), "no back end ran");
}

#[test]
fn a_case_on_an_abs_field_read_through_a_binding_selects_the_variant() {
    assert_exit_code(
        "binding",
        "struct Box[T] { abs item: Option[T], }
verb main() -> Int {
    erg b = Box[Int] { item: Option[Int].None, };
    return case b.item { Option.Some(_) => 0, Option.None => 42, };
}",
        42,
    );
}

#[test]
fn a_case_on_an_abs_field_of_a_struct_field_selects_the_variant() {
    assert_exit_code(
        "field",
        "struct Box[T] { abs item: Option[T], }
struct Holder { inner: Box[Int], }
verb main() -> Int {
    erg h = Holder { inner: Box[Int] { item: Option[Int].None, }, };
    return case h.inner.item { Option.Some(_) => 0, Option.None => 42, };
}",
        42,
    );
}

#[test]
fn a_case_on_an_abs_field_of_a_nested_struct_field_selects_the_variant() {
    assert_exit_code(
        "nested",
        "struct Box[T] { abs item: Option[T], }
struct Inner { box: Box[Int], }
struct Outer { inner: Inner, }
verb main() -> Int {
    erg o = Outer { inner: Inner { box: Box[Int] { item: Option[Int].None, }, }, };
    return case o.inner.box.item { Option.Some(_) => 0, Option.None => 42, };
}",
        42,
    );
}

#[test]
fn a_case_on_an_abs_field_of_an_array_element_selects_the_variant() {
    assert_exit_code(
        "array",
        "struct Box[T] { abs item: Option[T], }
verb main() -> Int {
    erg boxes = Array[Option[Box[Int]], 2]();
    boxes[1u32] = Option[Box[Int]].Some(Box[Int] { item: Option[Int].None, });
    return case abs boxes[1u32] {
        Option.Some(held) => case held.item { Option.Some(_) => 0, Option.None => 42, },
        Option.None => 1,
    };
}",
        42,
    );
}

#[test]
fn a_case_on_an_abs_field_binds_the_some_payload() {
    assert_exit_code(
        "payload",
        "struct Box[T] { abs item: Option[T], }
verb main() -> Int {
    erg b = Box[Int] { item: Option[Int].Some(42), };
    return case b.item { Option.Some(x) => x, Option.None => 0, };
}",
        42,
    );
}
