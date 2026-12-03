//! String literal escapes on every native back end (ADR-0137, bug #169): the bytes a program
//! writes for a literal with escapes, and the byte count and bytes `std::string` reads from it.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Backends compiled into this test build.
fn enabled_backends() -> Vec<&'static str> {
    let backends: Vec<&'static str> = [
        #[cfg(feature = "llvm")]
        "llvm",
        #[cfg(feature = "cranelift")]
        "cranelift",
    ]
    .to_vec();
    assert!(!backends.is_empty(), "no native backend is enabled");
    backends
}

fn build(directory: &Path, backend: &str, output: &Path, extra: &[&str]) {
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .current_dir(directory)
        .args(["build", "--emit", "exe", "--backend", backend, "-o"])
        .arg(output)
        .args(extra)
        .output()
        .expect("build");
    assert!(
        build.status.success(),
        "{backend} build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
}

/// Builds the single-file `source` with each back end, runs it, and returns the run.
fn run_single_file(name: &str, source: &str) -> Vec<(&'static str, Output)> {
    enabled_backends()
        .into_iter()
        .map(|backend| {
            let root = std::env::temp_dir()
                .join(format!("actus-escapes-{name}-{backend}-{}", unique_suffix()));
            let input = root.with_extension("act");
            let executable = root.with_extension("bin");
            fs::write(&input, source).expect("write source");
            build(&std::env::temp_dir(), backend, &executable, &[input.to_str().expect("path")]);
            let run = Command::new(&executable).output().expect("run");
            let _ = fs::remove_file(input);
            let _ = fs::remove_file(executable);
            (backend, run)
        })
        .collect()
}

const WRITTEN: &str = r#"verb main() {
    erg text: String = "a\tb\n\"q\" \\ \u{41}\u{e9}\u{1F600}!";
    print(string: abs text);
}
"#;

/// REQ-LEX-0001, REQ-LEX-0002, REQ-LEX-0005, BUG-0169
#[test]
fn a_literal_with_escapes_writes_the_decoded_bytes() {
    let expected: &[u8] = b"a\tb\n\"q\" \\ A\xc3\xa9\xf0\x9f\x98\x80!";
    for (backend, run) in run_single_file("write", WRITTEN) {
        assert_eq!(run.stdout, expected, "{backend} stdout");
        assert!(run.stderr.is_empty(), "{backend} stderr");
    }
}

const COUNTED: &str = r#"import { open std::string };

"""Entry point that returns 0 when the literal of the escapes has the decoded byte count and the decoded bytes at the checked indexes, and a nonzero code for the first mismatch."""
verb main() -> Int {
    erg text: String = "\u{e9}\n\u{1F600}\"\\\t";
    erg newline_index: Int = 2;
    erg first_emoji_byte_index: Int = 3;
    erg quote_index: Int = 7;
    erg backslash_index: Int = 8;
    erg length = string_length(text: abs text);
    erg newline = string_byte_at(text: abs text, index: erg newline_index);
    erg emoji = string_byte_at(text: abs text, index: erg first_emoji_byte_index);
    erg quote = string_byte_at(text: abs text, index: erg quote_index);
    erg backslash = string_byte_at(text: abs text, index: erg backslash_index);
    return case length {
        Result.Ok(count) => case newline {
            Result.Ok(first) => case emoji {
                Result.Ok(second) => case quote {
                    Result.Ok(third) => case backslash {
                        Result.Ok(fourth) => if count == 10 && first == 10 && second == 240 && third == 34 && fourth == 92 { 0 } else { 1 },
                        _ => 6,
                    },
                    _ => 5,
                },
                _ => 4,
            },
            _ => 3,
        },
        _ => 2,
    };
}
"#;

fn package(name: &str, source: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-escapes-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"escapes\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("manifest");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(root.join("src/main.act"), source).expect("source");
    root
}

/// REQ-LEX-0002, REQ-LEX-0005, BUG-0169
#[test]
fn std_string_sees_the_decoded_byte_count_and_bytes() {
    for backend in enabled_backends() {
        let root = package("counted", COUNTED);
        let executable = root.join("counted");
        build(&root, backend, &executable, &[]);
        let run = Command::new(&executable).output().expect("run");
        assert_eq!(run.status.code(), Some(0), "{backend}");
        let _ = fs::remove_dir_all(root);
    }
}
