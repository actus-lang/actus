//! A value `case` whose arm has no value is rejected by the analyzer (bug
//! #135) and never reaches code generation, on every back end that is built
//! in. The arm that ends in a `case` written with `;` is still built and run.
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

const VALUELESS_ARM: &str = "verb pick() -> Int {
    erg o = Option[Int].Some(1);
    return case dat o {
        Option.None => 30,
        Option.Some(_) => { erg x: Int = 5; },
    };
}
verb main() -> Int { return pick(); }";

const UNTYPED_CASE: &str = "verb pick() -> Int {
    erg o = Option[Int].Some(1);
    erg x = case dat o {
        Option.None => { erg a: Int = 1; },
        Option.Some(_) => { erg b: Int = 2; },
    };
    return 0;
}
verb main() -> Int { return pick(); }";

const UNTYPED_IF: &str = "verb pick(abs c: Bool) -> Int {
    erg x = if c { erg a: Int = 1; } else { erg b: Int = 2; };
    return 0;
}
verb main() -> Int { erg c: Bool = true; return pick(c: abs c); }";

const TAIL_IF: &str = "verb pick(abs c: Bool) -> Int {
    erg o = Option[Int].Some(1);
    return case dat o {
        Option.None => 30,
        Option.Some(_) => {
            if c { erg x: Int = 1; }
        },
    };
}
verb main() -> Int { erg c: Bool = true; return pick(c: abs c); }";

const SEMICOLON_TAIL: &str = "verb pick(abs inner: Option[Int]) -> Int {
    erg outer = Option[Int].Some(1);
    return case dat outer {
        Option.None => 30,
        Option.Some(_) => {
            case inner {
                Option.None => 31,
                Option.Some(_) => { return 0; },
            };
        },
    };
}
verb main() -> Int {
    erg inner = Option[Int].None;
    return pick(inner: abs inner);
}";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn build(label: &str, backend: &str, source: &str) -> (std::process::Output, std::path::PathBuf) {
    let root = std::env::temp_dir()
        .join(format!("actus-case-arm-values-{label}-{backend}-{}", unique_suffix()));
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

#[test]
fn a_valueless_case_arm_is_an_analyzer_error_on_every_back_end() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let (output, binary) = build("rejected", backend, VALUELESS_ARM);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{backend}: the build must fail");
        assert!(stderr.contains("error[E1025]"), "{backend}: {stderr}");
        assert!(stderr.contains("in `case`: expected `Int`, found `Void`"), "{backend}: {stderr}");
        assert!(!stderr.to_lowercase().contains("internal"), "{backend}: {stderr}");
        assert!(!binary.exists(), "{backend}: nothing may be built");
    }
}

#[test]
fn an_arm_ending_in_a_case_with_a_semicolon_builds_and_returns_its_value() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let (output, binary) = build("semicolon", backend, SEMICOLON_TAIL);
        assert!(output.status.success(), "{backend}: {}", String::from_utf8_lossy(&output.stderr));
        let status = Command::new(&binary).status().expect("run the program");
        let _ = fs::remove_file(binary);
        assert_eq!(status.code(), Some(31), "{backend}");
    }
}

#[test]
fn a_used_value_without_any_branch_value_is_an_analyzer_error_on_every_back_end() {
    for (label, source, construct) in [
        ("untyped-case", UNTYPED_CASE, "case"),
        ("untyped-if", UNTYPED_IF, "if"),
        ("tail-if", TAIL_IF, "case"),
    ] {
        for backend in [LLVM, CRANELIFT].into_iter().flatten() {
            let (output, binary) = build(label, backend, source);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{label} on {backend}: the build must fail");
            assert!(stderr.contains("error[E1025]"), "{label} on {backend}: {stderr}");
            assert!(
                stderr.contains(&format!("in `{construct}`")),
                "{label} on {backend}: {stderr}"
            );
            assert!(!stderr.contains("body-lowering"), "{label} on {backend}: {stderr}");
            assert!(!stderr.to_lowercase().contains("internal"), "{label} on {backend}: {stderr}");
            assert!(!binary.exists(), "{label} on {backend}: nothing may be built");
        }
    }
}

const PRINT_ARM: &str = "verb main() {
    erg c = true;
    erg x: Int = if c { println(int: 3); } else { 2 };
    print(int: x);
}";

#[test]
fn print_used_as_a_conditional_value_is_an_analyzer_error_on_every_back_end() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let (output, binary) = build("print-arm", backend, PRINT_ARM);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{backend}: the build must fail");
        assert!(stderr.contains("error[E1141]"), "{backend}: {stderr}");
        assert!(stderr.contains("`println` returns nothing"), "{backend}: {stderr}");
        assert!(!stderr.to_lowercase().contains("internal"), "{backend}: {stderr}");
        assert!(!binary.exists(), "{backend}: nothing may be built");
    }
}
