//! Bug #151: an `if` or `case` value of unsuffixed integer literals assigned
//! to a binding, a field or an element of a non-`Int` integer type, also with
//! a compound operator, builds and runs on every back end that is built in,
//! and the branch that is taken gives its value (ADR-0119).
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

/// A number no other call in this test process has used.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` on every back end that is built in, runs it and checks the
/// printed lines.
fn assert_output(label: &str, source: &str, expected: &[&str]) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-conditional-assignment-{label}-{backend}-{}", unique_suffix()));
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
        let output = Command::new(&binary).output().expect("run the program");
        let lines: Vec<String> =
            String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect();
        assert_eq!(lines, expected, "{label} on {backend}");
        assert_eq!(output.status.code(), Some(0), "{label} on {backend}");
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
        ran += 1;
    }
    assert!(ran > 0, "{label}: no back end is built in");
}

/// BUG-0151
#[test]
fn a_conditional_of_literals_assigned_to_a_binding_gives_the_taken_value() {
    for width in ["u8", "u16", "i32", "u32", "i64", "Usize"] {
        assert_output(
            &format!("binding-{width}"),
            &format!(
                "verb main() -> Int {{
    erg c: Int = 0;
    erg d: Int = 2;
    erg x: {width} = 0;
    x = if c == 0 {{ 8 }} else {{ 1 }};
    println(int: x as Int);
    x = if c == 1 {{ 8 }} else if d == 2 {{ 7 }} else {{ 1 }};
    println(int: x as Int);
    x = case d {{ 0 => 5, _ => if c == 0 {{ 6 }} else {{ 4 }}, }};
    println(int: x as Int);
    x = if c == 0 {{ case d {{ 2 => 9, _ => 3, }} }} else {{ 1 }};
    println(int: x as Int);
    return 0;
}}"
            ),
            &["8", "7", "6", "9"],
        );
    }
}

/// BUG-0151
#[test]
fn a_conditional_of_literals_in_a_compound_assignment_gives_the_taken_value() {
    for width in ["u8", "u16", "i32", "u32", "i64", "Usize"] {
        assert_output(
            &format!("compound-{width}"),
            &format!(
                "verb main() -> Int {{
    erg c: Int = 0;
    erg x: {width} = 20;
    x += if c == 0 {{ 8 }} else {{ 1 }};
    println(int: x as Int);
    x -= case c {{ 0 => 3, _ => 4, }};
    println(int: x as Int);
    x *= if c == 1 {{ 2 }} else {{ 2 }};
    println(int: x as Int);
    return 0;
}}"
            ),
            &["28", "25", "50"],
        );
    }
}

/// BUG-0151
#[test]
fn a_conditional_of_literals_assigned_to_a_field_or_an_element_gives_the_taken_value() {
    for width in ["u8", "u16", "i32", "u32", "i64", "Usize"] {
        assert_output(
            &format!("place-{width}"),
            &format!(
                "struct S {{ a: {width}, }}
verb main() -> Int {{
    erg c: Int = 0;
    erg s = S {{ a: 0, }};
    s.a = if c == 0 {{ 8 }} else {{ 1 }};
    println(int: s.a as Int);
    s.a += case c {{ 0 => 2, _ => 3, }};
    println(int: s.a as Int);
    erg xs: Array[{width}, 2] = Array[{width}, 2]();
    xs[0] = if c == 0 {{ 8 }} else {{ 1 }};
    xs[1] = case c {{ 0 => if c == 1 {{ 5 }} else {{ 6 }}, _ => 1, }};
    xs[1] += if c == 0 {{ 4 }} else {{ 1 }};
    println(int: xs[0] as Int);
    println(int: xs[1] as Int);
    return 0;
}}"
            ),
            &["8", "10", "8", "10"],
        );
    }
}
