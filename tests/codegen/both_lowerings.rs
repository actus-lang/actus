//! Programs that are made by both lowerings, from the syntax tree and from MIRA (ADR-0148, step
//! M3), on every back end that is built in, and then run. No test target uses every check.
#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub const BACKENDS: &[&str] = &[
    #[cfg(feature = "llvm")]
    "llvm",
    #[cfg(feature = "cranelift")]
    "cranelift",
];

/// The lowerings, by the value of `ACTUS_LOWERING`.
pub const LOWERINGS: [&str; 2] = ["ast", "mira"];

/// A number no other call in this test process has used, so that tests that run in parallel never
/// share a file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// What a program does.
pub struct Done {
    pub stdout: String,
    pub stderr: String,
    pub exit: Option<i32>,
}

/// Runs `binary`. A program that does not end within a minute is stopped.
fn ended(binary: &PathBuf) -> Output {
    let output = |name: &str| fs::File::create(binary.with_extension(name)).expect("output");
    let mut child = Command::new(binary)
        .stdout(output("out"))
        .stderr(output("err"))
        .spawn()
        .expect("start the program");
    let limit = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait for the program") {
            break status;
        }
        if Instant::now() > limit {
            child.kill().expect("stop the program");
            child.wait().expect("end the program");
            panic!("{} does not end", binary.display());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let read = |name: &str| {
        let path = binary.with_extension(name);
        let bytes = fs::read(&path).expect("read the output");
        let _ = fs::remove_file(path);
        bytes
    };
    Output { status, stdout: read("out"), stderr: read("err") }
}

pub fn run(source: &str, backend: &str, lowering: &str) -> Done {
    let root = std::env::temp_dir()
        .join(format!("actus-lowerings-{backend}-{lowering}-{}", unique_suffix()));
    let (input, binary) = (root.with_extension("act"), root.with_extension("bin"));
    fs::write(&input, source).expect("write the program");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .env("ACTUS_LOWERING", lowering)
        .output()
        .expect("start the build");
    let _ = fs::remove_file(&input);
    let report = String::from_utf8_lossy(&build.stderr);
    assert!(build.status.success(), "{lowering} on {backend}: {report}");
    let output = ended(&binary);
    let _ = fs::remove_file(&binary);
    let _ = fs::remove_file(root.with_extension("symbols"));
    Done {
        stdout: String::from_utf8(output.stdout).expect("text"),
        stderr: String::from_utf8(output.stderr).expect("text"),
        exit: output.status.code(),
    }
}

/// Checks that `source` writes `expected`, and nothing as an error, and ends with 0.
pub fn assert_writes(source: &str, expected: &str) {
    for backend in BACKENDS {
        for lowering in LOWERINGS {
            let done = run(source, backend, lowering);
            let found = (done.stdout.as_str(), done.stderr.as_str(), done.exit);
            assert_eq!(found, (expected, "", Some(0)), "{lowering} on {backend}");
        }
    }
}

/// Checks that a program that writes `1` and then does `actions` is stopped with `reason` at the
/// operator `operator`.
pub fn assert_stops(actions: &str, reason: &str, operator: &str) {
    let line = format!("println(int: 1); {actions}");
    let column = line.find(operator).expect("the operator is written") + 1;
    let source = format!("verb main() {{\n{line}\n}}\n");
    for backend in BACKENDS {
        for lowering in LOWERINGS {
            let Done { stdout, stderr, exit } = run(&source, backend, lowering);
            assert_eq!((stdout.as_str(), exit), ("1\n", Some(101)), "{lowering} on {backend}");
            let begins = stderr.starts_with(&format!("error: {reason} at "));
            let ends = stderr.ends_with(&format!(":2:{column}\n"));
            assert!(begins && ends, "{lowering} on {backend}: {stderr}");
        }
    }
}
