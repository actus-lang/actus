//! An unsuffixed integer literal takes its type from the declared place it is written into, when
//! the value fits (ADR-0052, REQ-TYPE-0029). Code generation wrote the literal at the default
//! `Int` width instead: into the payload of `Result[i64, Int]`, `Option[i64]` or an enum variant
//! it stored four bytes of an eight-byte payload, so Cranelift left the upper bytes uninitialised
//! and both back ends read a negative value as a large positive one, and `as Int` then failed
//! with "integer value out of range" (bug #222). A literal beyond the range of `Int` was cut to
//! 32 bits before it was widened into a struct field, a return value or an argument. Each
//! program prints the values it reads back, on every back end that is built in, under valgrind
//! when it is installed.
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
/// with 99 on a definite leak, an invalid access or a read of uninitialised memory, and checks that it prints `expected` and
/// exits with 0. Without valgrind the test reports that it did not run.
fn assert_clean_run(label: &str, source: &str, expected: &str) {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-wide-literal-{label}-{backend}-{}", unique_suffix()));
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
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(stdout, expected, "{label} on {backend}");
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

/// `main` that prints the line of every `show_*` verb of a test.
fn program(verbs: &str, shows: &[&str]) -> String {
    let calls: String = shows.iter().map(|show| format!("println(int: {show}()); ")).collect();
    format!("{verbs} verb main() -> Int {{ {calls}return 0; }}\n")
}

/// The `Ok` and the `Err` payload of a wide `Result` hold a literal at the declared width, a
/// negative one and one beyond the range of `Int` included.
/// REQ-TYPE-0029, BUG-0222
#[test]
fn a_literal_result_payload_takes_the_declared_wide_type() {
    let verbs = "verb small() -> Result[i64, Int] { return Ok(5); } \
         verb negative() -> Result[i64, Int] { return Ok(-5); } \
         verb large() -> Result[i64, Int] { return Ok(-5000000000); } \
         verb failed() -> Result[Int, i64] { return Err(-6); } \
         verb show_small() -> Int { erg r = small(); \
         return case dat r { Result.Ok(n) => n as Int, Result.Err(e) => e, }; } \
         verb show_negative() -> Int { erg r = negative(); \
         return case dat r { Result.Ok(n) => n as Int, Result.Err(e) => e, }; } \
         verb show_large() -> Int { erg r = large(); \
         return case dat r { Result.Ok(n) => (n / 1000i64) as Int, Result.Err(e) => e, }; } \
         verb show_failed() -> Int { erg r = failed(); \
         return case dat r { Result.Ok(n) => n, Result.Err(e) => e as Int, }; }";
    let source = program(verbs, &["show_small", "show_negative", "show_large", "show_failed"]);
    assert_clean_run("result", &source, "5\n-5\n-5000000\n-6\n");
}

/// The payload of `Option[i64]` and of an enum variant of `i64` or `u64` holds a literal at the
/// declared width.
/// REQ-TYPE-0029, BUG-0222
#[test]
fn a_literal_option_or_variant_payload_takes_the_declared_wide_type() {
    let verbs = "enum Wide { Big(i64), Small, } enum Count { Many(u64), None, } \
         verb some() -> Option[i64] { return Option[i64].Some(-7); } \
         verb big() -> Wide { return Wide.Big(-8); } \
         verb many() -> Count { return Count.Many(5000000000); } \
         verb show_some() -> Int { erg o = some(); \
         return case dat o { Option.Some(n) => n as Int, Option.None => 0, }; } \
         verb show_big() -> Int { erg w = big(); \
         return case dat w { Wide.Big(n) => n as Int, Wide.Small => 0, }; } \
         verb show_many() -> Int { erg c = many(); \
         return case dat c { Count.Many(n) => (n / 1000u64) as Int, Count.None => 0, }; }";
    let source = program(verbs, &["show_some", "show_big", "show_many"]);
    assert_clean_run("variant", &source, "-7\n-8\n5000000\n");
}

/// An unsigned payload of every width holds its literal, the largest values of each width
/// included.
/// REQ-TYPE-0029, BUG-0222
#[test]
fn a_literal_unsigned_payload_keeps_its_value_at_every_width() {
    let verbs = "verb byte() -> Result[u8, Int] { return Ok(200); } \
         verb half() -> Result[u16, Int] { return Ok(60000); } \
         verb word() -> Result[u32, Int] { return Ok(4000000000); } \
         verb long() -> Result[u64, Int] { return Ok(5000000000); } \
         verb show_byte() -> Int { erg r = byte(); \
         return case dat r { Result.Ok(n) => n as Int, Result.Err(e) => e, }; } \
         verb show_half() -> Int { erg r = half(); \
         return case dat r { Result.Ok(n) => n as Int, Result.Err(e) => e, }; } \
         verb show_word() -> Int { erg r = word(); \
         return case dat r { Result.Ok(n) => (n / 1000u32) as Int, Result.Err(e) => e, }; } \
         verb show_long() -> Int { erg r = long(); \
         return case dat r { Result.Ok(n) => (n / 1000u64) as Int, Result.Err(e) => e, }; }";
    let source = program(verbs, &["show_byte", "show_half", "show_word", "show_long"]);
    assert_clean_run("unsigned", &source, "200\n60000\n4000000\n5000000\n");
}

/// A literal beyond the range of `Int` keeps its value in a struct field, an assigned field, a
/// return value and an argument of a wide type.
/// REQ-TYPE-0029, BUG-0222
#[test]
fn a_literal_beyond_int_keeps_its_value_in_a_wide_place() {
    let verbs = "struct Holder { wide: u64, signed: i64, } \
         verb long() -> u64 { return 5000000000; } \
         verb thousands(erg x: i64) -> Int { return (x / 1000i64) as Int; } \
         verb show_field() -> Int { erg h = Holder { wide: 5000000000, signed: -9, }; \
         return (h.wide / 1000u64) as Int + h.signed as Int; } \
         verb show_assigned() -> Int { erg h = Holder { wide: 1, signed: 2, }; \
         h.signed = -6000000000; return (h.signed / 1000i64) as Int; } \
         verb show_return() -> Int { return (long() / 1000u64) as Int; } \
         verb show_argument() -> Int { return thousands(x: -7000000000); }";
    let source = program(verbs, &["show_field", "show_assigned", "show_return", "show_argument"]);
    assert_clean_run("places", &source, "4999991\n-6000000\n5000000\n-7000000\n");
}
