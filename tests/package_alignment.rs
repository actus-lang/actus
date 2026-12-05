//! ADR-0139 and ADR-0140: the templates of `actus new` do not ignore the
//! lockfile, and a package that needs a newer compiler is refused.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn temporary_directory(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-alignment-{name}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create directory");
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

const IGNORED: &str = "/capsula/\n*.o\n*.bin\n*.actus\n";

/// REQ-PKG-0066
#[test]
fn the_templates_do_not_ignore_the_lockfile_and_keep_the_other_ignored_files() {
    let parent = temporary_directory("gitignore");
    for (name, extra) in [("program", None), ("library", Some("--lib"))] {
        let mut arguments = vec!["new", name, "--no-git"];
        arguments.extend(extra);
        let created = actus(&parent, &arguments);
        assert!(created.status.success(), "{}", stderr(&created));
        let ignore = fs::read_to_string(parent.join(name).join(".gitignore")).expect("ignore");
        assert_eq!(ignore, IGNORED, "{name}");
        assert!(parent.join(name).join("Actus.lock").is_file(), "{name} has a lockfile to commit");
    }
    let init = parent.join("initialized");
    fs::create_dir_all(&init).expect("create directory");
    assert!(actus(&init, &["init", "--no-git"]).status.success());
    assert_eq!(fs::read_to_string(init.join(".gitignore")).expect("ignore"), IGNORED);
}

fn project_needing(minimum: &str) -> PathBuf {
    let root = temporary_directory("minimum");
    fs::create_dir_all(root.join("src")).expect("create directory");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"needy\"\nversion = \"0.1.0\"\nentry = \"main\"\nminimum_compiler = \"{minimum}\"\n"
        ),
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "verb main() -> Int { return 0; }\n").expect("write main");
    root
}

/// REQ-PKG-0069
#[test]
fn a_package_that_needs_a_newer_compiler_is_refused_by_the_commands_that_read_it() {
    let root = project_needing("99.2.0");
    for command in ["check", "build", "run", "test"] {
        let output = actus(&root, &[command]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        let message = stderr(&output);
        assert!(
            message.contains(&format!(
                "Actus.toml: error[E1800] at 5:20: the package `needy` needs actus >= 99.2.0; this is actus {}",
                env!("CARGO_PKG_VERSION")
            )),
            "{command}: {message}"
        );
    }
}

/// REQ-PKG-0069
#[test]
fn a_package_that_needs_this_compiler_or_an_older_one_is_accepted() {
    for minimum in ["0.1.0", env!("CARGO_PKG_VERSION")] {
        let output = actus(&project_needing(minimum), &["check"]);
        assert!(output.status.success(), "{minimum}: {}", stderr(&output));
    }
}
