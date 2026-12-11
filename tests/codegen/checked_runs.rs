//! Programs of one file that are built on every back end and run under
//! valgrind when it is installed, so a leak, a double free or a read of a freed
//! block fails the test. A run without valgrind says so.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::cli_objects;

fn fixture_root(label: &str, backend: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let suffix = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let root = std::env::temp_dir().join(format!("actus-checked-run-{label}-{backend}-{suffix}"));
    fs::create_dir_all(&root).expect("create the fixture directory");
    root
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Runs `binary`, under valgrind when it is installed, which exits with 99 on
/// a definite leak or an invalid access.
fn execute(binary: &Path) -> Output {
    if !valgrind_installed() {
        eprintln!("valgrind is not installed: the program runs without the leak check");
        return Command::new(binary).output().expect("run the program");
    }
    Command::new("valgrind")
        .args(["--error-exitcode=99", "--leak-check=full", "--errors-for-leak-kinds=definite"])
        .arg(binary)
        .output()
        .expect("start valgrind")
}

/// Runs `source` on every back end; it prints `expected`, its lines joined by
/// spaces, and exits with 0.
pub fn assert_prints(label: &str, source: &str, expected: &str) {
    cli_objects::on_every_backend(|backend| {
        let root = fixture_root(label, backend);
        fs::write(root.join("main.act"), source).expect("write the source");
        assert_run(&root, label, (backend, &["main.act"]), expected);
    });
}

const MANIFEST: &str = "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\
    entry = \"main\"\n\n[build]\nruntime = \"std\"\n";

/// [`assert_prints`] for a project of the source files `files`.
pub fn assert_project_prints(label: &str, files: &[(&str, &str)], expected: &str) {
    cli_objects::on_every_backend(|backend| {
        let root = fixture_root(label, backend);
        for (path, content) in files.iter().chain(&[("Actus.toml", MANIFEST)]) {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            fs::write(path, content).expect("write the source");
        }
        let lock = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
        lock.expect("write Actus.lock");
        assert_run(&root, label, (backend, &[]), expected);
    });
}

/// Builds the program in `root` on `backend` and runs it.
fn assert_run(root: &Path, label: &str, (backend, input): (&str, &[&str]), expected: &str) {
    let binary = root.join("program");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("build")
        .args(input)
        .args(["--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(root)
        .output()
        .expect("start the build");
    let errors = String::from_utf8_lossy(&build.stderr).into_owned();
    assert!(build.status.success(), "{label} on {backend}: {errors}");
    let output = execute(&binary);
    let _ = fs::remove_dir_all(root);
    let printed = String::from_utf8_lossy(&output.stdout).lines().collect::<Vec<_>>().join(" ");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(printed, expected, "{label} on {backend}: {errors}");
    assert_eq!(output.status.code(), Some(0), "{label} on {backend}: {errors}");
}
