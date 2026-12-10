//! An owner bound by `?` (`erg scratch = scratch_new()?;`) keeps the nominal
//! type of the `Ok` payload, so it can be lent as an `ins` argument of a plain
//! verb, a role method or a generic-bound receiver in the one call form, on
//! LLVM and on Cranelift (bug #163: a `?`-bound `Buffer` lost its nominal type
//! and failed the caller-owned storage check of an `ins` argument). The
//! standard library's `copy_stream` needs this to call `read(self: ins
//! reader, buffer: ins scratch)`. A `?`-bound struct owner is lent the same
//! way. Every expected output is what the same program prints with a literal
//! `Buffer[8]` instead of `?`, or in the method form.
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

const BACKENDS_BUILT: usize =
    cfg!(feature = "llvm") as usize + cfg!(feature = "cranelift") as usize;

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` on every back end that is built in, runs it, and checks
/// what it printed and the exit status.
fn assert_runs(label: &str, source: &str, expected_output: &str, expected_status: i32) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-explicit-parity-{label}-{backend}-{}", unique_suffix()));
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
        let run = Command::new(&binary).output().expect("run the program");
        assert_eq!(String::from_utf8_lossy(&run.stdout), expected_output, "{label} on {backend}");
        assert_eq!(run.status.code(), Some(expected_status), "{label} on {backend}");
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
        ran += 1;
    }
    assert_eq!(ran, BACKENDS_BUILT, "{label}: every built back end runs");
}

const PRELUDE: &str = "enum Fail { Bad, } struct Rd { n: Int, } \
role Reader { verb read(ins self: Self, ins buffer: Buffer) -> Int; } \
perform Reader for Rd { verb read(ins self: Rd, ins buffer: Buffer) -> Int { \
self.n = self.n + 1; return buffer_length(buffer: abs buffer) + self.n; } } \
verb touch(ins buffer: Buffer) -> Int { return buffer_length(buffer: abs buffer); } \
verb scratch_new() -> Result[Buffer, Fail] { return Result[Buffer, Fail].Ok(Buffer[8]); } ";

/// Runs `call` with `erg scratch` bound by `?` and prints the Int it returns.
fn assert_call(label: &str, helpers: &str, call: &str, expected: &str) {
    let source = format!(
        "{PRELUDE}{helpers}verb run() -> Result[Int, Fail] {{ erg r = Rd {{ n: 0, }}; \
         erg scratch = scratch_new()?; erg x: Int = {call}; return Result[Int, Fail].Ok(x); }} \
         verb main() -> Int {{ erg out = run(); \
         case dat out {{ Result.Ok(v) => {{ println(int: v); }}, Result.Err(e) => {{ println(int: -1); }}, }}; \
         return 0; }}\n"
    );
    assert_runs(label, &source, expected, 0);
}

/// REQ-VIEW-0054, REQ-TYPE-0012, BUG-0163
#[test]
fn an_ins_buffer_bound_by_a_try_is_lent_to_a_role_method() {
    assert_call("receiver", "", "read(self: ins r, buffer: ins scratch)", "9\n");
}

/// REQ-VIEW-0054, BUG-0163
#[test]
fn an_ins_buffer_bound_by_a_try_is_lent_to_a_plain_verb() {
    assert_call("plain", "", "touch(buffer: ins scratch)", "8\n");
}

/// REQ-VIEW-0054, REQ-TYPE-0012, BUG-0163
#[test]
fn an_ins_buffer_bound_by_a_try_is_lent_through_a_generic_bound_receiver() {
    let source = format!(
        "{PRELUDE}verb via[R: Reader](ins reader: R) -> Result[Int, Fail] {{ \
         erg scratch = scratch_new()?; erg x: Int = read(self: ins reader, buffer: ins scratch); \
         return Result[Int, Fail].Ok(x); }} \
         verb main() -> Int {{ erg r = Rd {{ n: 0, }}; erg out = via(reader: ins r); \
         case dat out {{ Result.Ok(v) => {{ println(int: v); }}, Result.Err(e) => {{ println(int: -1); }}, }}; \
         return 0; }}\n"
    );
    assert_runs("generic", &source, "9\n", 0);
}

const STRUCT_PRELUDE: &str = "enum Fail { Bad, } struct Counter { n: Int, } \
verb make() -> Result[Counter, Fail] { return Result[Counter, Fail].Ok(Counter { n: 4, }); } \
verb bump(ins self: Counter) -> Int { self.n = self.n + 1; return self.n; } \
verb read_count(ins counter: Counter) -> Int { counter.n = counter.n + 2; return counter.n; } ";

/// Runs `call` with `erg c` bound by `?` to a struct and prints the Int it
/// returns followed by the field the call changed in place.
fn assert_struct_call(label: &str, call: &str, expected: &str) {
    let source = format!(
        "{STRUCT_PRELUDE}verb run() -> Result[Int, Fail] {{ erg c = make()?; \
         erg x: Int = {call}; return Result[Int, Fail].Ok(x + c.n); }} \
         verb main() -> Int {{ erg out = run(); \
         case dat out {{ Result.Ok(v) => {{ println(int: v); }}, Result.Err(e) => {{ println(int: -1); }}, }}; \
         return 0; }}\n"
    );
    assert_runs(label, &source, expected, 0);
}

/// REQ-VIEW-0054, BUG-0163
#[test]
fn an_ins_struct_bound_by_a_try_is_lent_to_a_plain_verb() {
    assert_struct_call("struct-plain", "read_count(counter: ins c)", "12\n");
}

/// REQ-VIEW-0054, REQ-TYPE-0012, BUG-0163
#[test]
fn an_ins_struct_bound_by_a_try_is_the_explicit_receiver() {
    assert_struct_call("struct-receiver", "bump(self: ins c)", "10\n");
}
