//! A participant writes its role at every call, and a value does not
//! (ADR-0151). These tests drive the CLI: the accepted values run on every
//! back end that is built in with the results they compute, and `actus fix`
//! writes the role that a participant was given without.
#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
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

/// A path no other call in this test process has used.
fn scratch(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "actus-participant-roles-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn actus(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus")).args(arguments).output().expect("start actus")
}

/// A project whose entry is `source`; returns its root and the entry file.
fn project(label: &str, source: &str) -> (PathBuf, PathBuf) {
    let root = scratch(label);
    fs::create_dir_all(root.join("src")).expect("create project");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"roles\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    let entry = root.join("src/main.act");
    fs::write(&entry, source).expect("write program");
    (root, entry)
}

fn actus_in(root: &std::path::Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("start actus")
}

const VALUES: &str = r#""""Returns its observed value and one."""
verb next(abs value: Int) -> Int {
    return value + 1;
}

"""Writes an observed text and returns the two values it was given."""
verb total(abs text: String, dat extra: Int, erg more: u8) -> Int {
    println(string: abs text);
    return extra + more as Int;
}

"""Returns 2 for any observed item."""
verb two[T](abs item: T) -> Int {
    return 2;
}

"""Adds the results of calls that give scalars without a role."""
verb main() -> Int {
    erg v = 3;
    erg a = next(value: v);
    erg b = next(value: 5 + v);
    erg c = next(value: erg v);
    erg d = total(text: "hello", extra: abs v, more: 4u8);
    erg e = two[Int](item: v);
    erg f = copy(value: v);
    erg xs: Array[Int, 2] = Array[Int, 2]();
    xs[1] = 7;
    erg h = next(value: xs[1]);
    println(int: a + b + c + d + e + f + h);
    return v;
}
"#;

/// REQ-COPY-0028, REQ-COPY-0030, REQ-OWN-0091
#[test]
fn scalars_and_a_string_literal_given_without_a_role_run_on_every_backend() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = scratch(backend);
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, VALUES).expect("write program");
        let build = actus(&[
            "build",
            input.to_str().unwrap(),
            "--backend",
            backend,
            "--emit",
            "exe",
            "-o",
            binary.to_str().unwrap(),
        ]);
        assert!(build.status.success(), "{backend}: {}", String::from_utf8_lossy(&build.stderr));
        let run = Command::new(&binary).output().expect("run the program");
        assert_eq!(String::from_utf8_lossy(&run.stdout), "hello\n37\n", "{backend}");
        assert_eq!(run.status.code(), Some(3), "{backend}: the caller's value is unchanged");
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
    }
}

const PARTICIPANTS: &str = r#""""Observes a buffer."""
verb observe(abs bytes: Buffer) -> Int {
    return buffer_length(buffer: bytes) as Int;
}

"""Gives buffers and a text without their roles."""
verb main() -> Int {
    erg data: Buffer = Buffer[0];
    append(data, 1u8);
    append(handle: data, byte: 2u8);
    erg text: String = "t";
    println(string: text);
    return observe(bytes: data);
}
"#;

const FIXED: &str = r#""""Observes a buffer."""
verb observe(abs bytes: Buffer) -> Int {
    return buffer_length(buffer: abs bytes) as Int;
}

"""Gives buffers and a text without their roles."""
verb main() -> Int {
    erg data: Buffer = Buffer[0];
    append(ins data, 1u8);
    append(handle: ins data, byte: 2u8);
    erg text: String = "t";
    println(string: abs text);
    return observe(bytes: abs data);
}
"#;

/// REQ-OWN-0089, REQ-OWN-0090, REQ-DIAG-0028
#[test]
fn actus_fix_writes_the_role_of_every_participant_and_the_program_checks() {
    let (root, entry) = project("fix", PARTICIPANTS);
    let check = actus_in(&root, &["check"]);
    assert_eq!(check.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&check.stderr).contains("error[E1016]"));
    let fix = actus_in(&root, &["fix"]);
    assert_eq!(fix.status.code(), Some(0), "{}", String::from_utf8_lossy(&fix.stderr));
    assert_eq!(fs::read_to_string(&entry).expect("read program"), FIXED);
    let _ = fs::remove_dir_all(root);
}

const UNLABELLED: &str = r#""""Writes a text and a buffer without labels."""
verb main() {
    erg text: String = "t";
    erg data: Buffer = Buffer[0];
    println(text);
    print(data);
    println("done");
}
"#;

const LABELLED: &str = r#""""Writes a text and a buffer without labels."""
verb main() {
    erg text: String = "t";
    erg data: Buffer = Buffer[0];
    println(string: abs text);
    print(buffer: abs data);
    println(string: "done");
}
"#;

/// REQ-DIAG-0028, REQ-OWN-0090
#[test]
fn the_fix_of_an_unlabelled_console_call_writes_the_role_of_a_participant() {
    let (root, entry) = project("console", UNLABELLED);
    let fix = actus_in(&root, &["fix"]);
    assert_eq!(fix.status.code(), Some(0), "{}", String::from_utf8_lossy(&fix.stderr));
    assert_eq!(fs::read_to_string(&entry).expect("read program"), LABELLED);
    let _ = fs::remove_dir_all(root);
}
