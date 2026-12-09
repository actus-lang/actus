//! BUG-0188: `actus new` and `actus init` take their options before or after the
//! project name; `actus new --lib geo` was rejected as an unknown option while
//! `actus new geo --lib` worked. A really unknown option and a second name are
//! still rejected (REQ-CLI-0033).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn scratch(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let directory = std::env::temp_dir().join(format!(
        "actus-new-order-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("create scratch directory");
    directory
}

fn actus(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(directory)
        .output()
        .expect("run actus")
}

fn manifest(directory: &Path, project: &str) -> String {
    fs::read_to_string(directory.join(project).join("Actus.toml")).expect("manifest")
}

/// REQ-CLI-0033, BUG-0188
#[test]
fn new_takes_the_library_option_before_the_name() {
    let directory = scratch("lib-before");
    let output = actus(&directory, &["new", "--lib", "geo"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(manifest(&directory, "geo").contains("kind = \"library\""));
    let _ = fs::remove_dir_all(directory);
}

/// REQ-CLI-0033, BUG-0188
#[test]
fn new_takes_no_git_before_the_name() {
    let directory = scratch("git-before");
    let output = actus(&directory, &["new", "--no-git", "other"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(directory.join("other/Actus.toml").is_file());
    assert!(!directory.join("other/.git").exists());
    let _ = fs::remove_dir_all(directory);
}

/// REQ-CLI-0033, BUG-0188
#[test]
fn new_takes_options_with_values_on_both_sides_of_the_name() {
    let directory = scratch("values");
    let output = actus(&directory, &["new", "--runtime", "core", "mid", "--vcs", "none", "--lib"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let text = manifest(&directory, "mid");
    assert!(text.contains("kind = \"library\"") && !text.contains("runtime = \"std\""), "{text}");
    assert!(!directory.join("mid/.git").exists());
    let _ = fs::remove_dir_all(directory);
}

/// REQ-CLI-0033, BUG-0188
#[test]
fn init_takes_its_options_in_any_order() {
    let directory = scratch("init");
    let output = actus(&directory, &["init", "--no-git", "--lib"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(manifest(&directory, ".").contains("kind = \"library\""));
    assert!(!directory.join(".git").exists());
    let _ = fs::remove_dir_all(directory);
}

/// REQ-CLI-0033, BUG-0188
#[test]
fn an_unknown_option_and_a_second_name_are_still_rejected() {
    let directory = scratch("reject");
    for (arguments, expected) in [
        (vec!["new", "--bogus", "geo"], "unknown option `--bogus` for `actus new`"),
        (vec!["new", "geo", "--bogus"], "unknown option `--bogus` for `actus new`"),
        (vec!["new", "geo", "second"], "unexpected argument `second` for `actus new`"),
        (vec!["new", "--lib"], "missing project name"),
        (vec!["new"], "missing project name"),
        (vec!["init", "name"], "unexpected argument `name` for `actus init`"),
    ] {
        let output = actus(&directory, &arguments);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {stderr}");
        assert!(stderr.contains(expected), "{arguments:?}: {stderr}");
    }
    assert_eq!(fs::read_dir(&directory).expect("list").count(), 0, "no project is created");
    let _ = fs::remove_dir_all(directory);
}

/// REQ-CLI-0033, BUG-0188
#[test]
fn the_help_of_new_and_init_states_the_order_of_the_options() {
    let directory = scratch("help");
    for (command, rule) in [
        ("new", "The options may come before or after `<name>`."),
        ("init", "The options may come in any order."),
    ] {
        let output = actus(&directory, &[command, "--help"]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{command}: {stdout}");
        assert!(stdout.contains(rule), "{command}: {stdout}");
    }
    let _ = fs::remove_dir_all(directory);
}
