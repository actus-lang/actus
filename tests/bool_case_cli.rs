//! A `case` on `Bool` with only `true` and `false` arms (bug #136) is built
//! and run on every back end that is built in; the exit code tells the arm.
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

fn program(flag: &str) -> String {
    format!(
        "verb pick(abs c: Bool) -> Int {{
    return case c {{
        true => 11,
        false => 22,
    }};
}}
verb main() -> Int {{
    erg c: Bool = {flag};
    return pick(c: abs c);
}}"
    )
}

fn run(label: &str, backend: &str, source: &str) -> Option<i32> {
    let root =
        std::env::temp_dir().join(format!("actus-bool-case-{label}-{backend}-{}", unique_suffix()));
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

#[test]
fn a_bool_case_with_true_and_false_arms_runs_the_selected_arm() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(run("true", backend, &program("true")), Some(11), "true on {backend}");
        assert_eq!(run("false", backend, &program("false")), Some(22), "false on {backend}");
    }
}
