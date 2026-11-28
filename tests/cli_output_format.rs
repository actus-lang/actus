use std::process::{Command, Output};

fn actus(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus")).args(arguments).output().expect("run actus")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_identity_document(output: &Output) {
    assert!(output.status.success(), "{}", stderr(output));
    let document: serde_json::Value =
        serde_json::from_str(&stdout(output)).expect("version output is JSON");
    assert_eq!(document["schema_version"], 1);
    assert!(document["actus_version"].is_string());
}

#[test]
fn version_command_prints_json_identity() {
    assert_identity_document(&actus(&["version", "--format", "json"]));
}

#[test]
fn version_flag_prints_json_identity() {
    assert_identity_document(&actus(&["--version", "--format", "json"]));
}

#[test]
fn format_human_equals_default_output() {
    let default = actus(&["version"]);
    let human = actus(&["version", "--format", "human"]);
    assert!(human.status.success());
    assert_eq!(stdout(&human), stdout(&default));
    assert!(stdout(&human).starts_with("actus "));
}

#[test]
fn json_option_is_rejected() {
    let output = actus(&["version", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("unknown option `--json`"));
}

#[test]
fn unknown_format_name_lists_accepted_names() {
    let output = actus(&["version", "--format", "sarif"]);
    assert_eq!(output.status.code(), Some(2));
    let message = stderr(&output);
    assert!(message.contains("`sarif`"), "{message}");
    assert!(message.contains("`human`") && message.contains("`json`"), "{message}");
}

#[test]
fn format_without_value_is_rejected() {
    let output = actus(&["version", "--format"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("missing value after `--format`"));
}

#[test]
fn repeated_format_is_rejected() {
    let output = actus(&["version", "--format", "json", "--format", "json"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("duplicate `--format`"));
}
