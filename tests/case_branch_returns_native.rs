//! BUG-0258: a `case` whose branches return, as a returned `case` and as a
//! statement `case` with nothing after it, builds and runs on every back end
//! that is built in, and each branch returns its own value.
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

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

const SOURCE: &str = "enum Fault { Lost, }\n\
    verb picked(erg flag: Bool) -> Result[Int, Fault] {\n\
        case flag {\n\
            true => { return Err(Fault.Lost); },\n\
            false => {\n\
                erg result: Result[Int, Fault] = Ok(7);\n\
                return result;\n\
            },\n\
        };\n\
    }\n\
    verb given(erg flag: Bool) -> Result[Int, Fault] {\n\
        return case flag {\n\
            true => Err(Fault.Lost),\n\
            false => {\n\
                erg result: Result[Int, Fault] = Ok(5);\n\
                return result;\n\
            },\n\
        };\n\
    }\n\
    verb main() -> Int {\n\
        erg first = picked(flag: false);\n\
        erg second = given(flag: false);\n\
        erg third = picked(flag: true);\n\
        erg a = case dat first { Result.Ok(value) => value, Result.Err(_) => 100, };\n\
        erg b = case dat second { Result.Ok(value) => value, Result.Err(_) => 100, };\n\
        erg c = case dat third { Result.Ok(value) => value, Result.Err(_) => 30, };\n\
        return a + b + c;\n\
    }\n";

/// BUG-0258
#[test]
fn returning_case_branches_run_on_every_backend() {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root =
            std::env::temp_dir().join(format!("actus-case-returns-{backend}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, SOURCE).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        let _ = fs::remove_file(&input);
        assert!(build.status.success(), "{backend}: {}", String::from_utf8_lossy(&build.stderr));
        let status = Command::new(&binary).status().expect("run the program");
        let _ = fs::remove_file(&binary);
        assert_eq!(status.code(), Some(42), "{backend}");
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}
