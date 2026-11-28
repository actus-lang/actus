//! `actus conformance` fails the run on every finding printed as an error,
//! with the exit status `check` uses, strict or not. A warning alone does not
//! fail a plain run.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::process::Output;

struct Repository {
    root: PathBuf,
}

impl Repository {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("actus-conformance-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src")).expect("create project");
        fs::write(root.join("Actus.toml"), "[package]\nname = \"gate\"\nversion = \"1.0.0\"\n")
            .expect("write manifest");
        fs::write(
            root.join("src/main.act"),
            "\"\"\"Entry point of the conformance fixture; it does nothing.\"\"\"\nverb main() {\n}\n",
        )
        .expect("write source");
        for directory in ["library/std/src", "library/std/tests", "tests", "docs/conformance"] {
            fs::create_dir_all(root.join(directory)).expect("create source root");
        }
        fs::write(root.join("docs/conformance/source-exceptions.toml"), "version = 1\n")
            .expect("write the source-exception manifest");
        Self { root }
    }

    fn conformance(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .arg("conformance")
            .current_dir(&self.root)
            .output()
            .expect("run actus")
    }
}

impl Drop for Repository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn conformance_without_findings_exits_zero() {
    let repository = Repository::new("clean");
    let output = repository.conformance();
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn conformance_fails_the_run_on_an_error_without_strict() {
    let repository = Repository::new("rust-fixture");
    fs::write(repository.root.join("library/std/tests/helper.rs"), "fn main() {}\n")
        .expect("write the forbidden Rust fixture");
    let output = repository.conformance();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[E1834]"), "{stderr}");
    assert_eq!(output.status.code(), Some(1), "{stderr}");
}
