//! The server in process: framing, the request loop on in-memory streams and
//! the confinement of paths. The tools through the real binary are tested in
//! `tests/cli_mcp.rs`.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::serve;
use super::tools::Confinement;
use super::transport::read_line;

fn directory(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("actus-mcp-unit-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("create the directory");
    directory
}

/// Serves `input` rooted at `root` and returns the response lines.
fn serve_bytes(root: &Path, input: &[u8]) -> Vec<Value> {
    let mut output = Vec::new();
    serve(root, Cursor::new(input.to_vec()), &mut output).expect("the session ends normally");
    String::from_utf8(output)
        .expect("UTF-8 output")
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect()
}

#[test]
fn a_line_ends_at_a_newline_and_loses_its_line_ending() {
    let mut reader = Cursor::new(b"one\r\n\n\ntwo\n".to_vec());
    assert_eq!(read_line(&mut reader).expect("read"), Some(b"one".to_vec()));
    assert_eq!(read_line(&mut reader).expect("read"), Some(b"two".to_vec()));
    assert_eq!(read_line(&mut reader).expect("read"), None);
}

#[test]
fn the_last_line_needs_no_newline() {
    let mut reader = Cursor::new(b"last".to_vec());
    assert_eq!(read_line(&mut reader).expect("read"), Some(b"last".to_vec()));
}

#[test]
fn the_server_answers_each_request_on_its_own_line_and_stops_at_the_end_of_input() {
    let root = directory("loop");
    let input = format!(
        "{}\n\n{}\r\n{}\n",
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": "two", "method": "ping" }),
    );
    let responses = serve_bytes(&root, input.as_bytes());
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(responses[1]["id"], "two");
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[test]
fn a_line_that_is_not_utf8_is_a_parse_error_and_the_session_goes_on() {
    let root = directory("not-utf8");
    let mut input = vec![0xff, 0xfe, b'\n'];
    input.extend_from_slice(
        json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }).to_string().as_bytes(),
    );
    input.push(b'\n');
    let responses = serve_bytes(&root, &input);
    assert_eq!(responses[0]["error"]["code"], -32700);
    assert_eq!(responses[1]["id"], 3);
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[test]
fn a_response_never_contains_a_raw_newline() {
    let root = directory("newline");
    let input = format!("{}\n", json!({ "jsonrpc": "2.0", "id": 1, "method": "no\nmethod" }));
    let mut output = Vec::new();
    serve(&root, Cursor::new(input.into_bytes()), &mut output).expect("serve");
    let text = String::from_utf8(output).expect("UTF-8");
    assert_eq!(text.matches('\n').count(), 1, "{text:?}");
    assert!(text.ends_with('\n'));
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[test]
fn a_root_that_does_not_exist_is_an_error_before_any_message() {
    let missing = std::env::temp_dir().join("actus-mcp-unit-missing-root");
    let result = serve(&missing, Cursor::new(Vec::new()), Vec::new());
    assert!(result.is_err());
}

fn confined(name: &str) -> (PathBuf, Confinement) {
    let root = directory(name);
    fs::create_dir_all(root.join("inside/src")).expect("create the project");
    fs::write(root.join("inside/src/main.act"), "").expect("write a file");
    fs::write(root.join("secret.act"), "").expect("write a file outside");
    let confinement = Confinement::new(&root.join("inside")).expect("confinement");
    (root, confinement)
}

#[test]
fn a_directory_inside_the_root_may_end_with_a_separator() {
    let (root, confinement) = confined("directory-separator");
    let expected = fs::canonicalize(root.join("inside/src")).expect("canonical");
    for given in ["src", "src/", "./src/"] {
        assert_eq!(confinement.existing(given).as_deref(), Ok(expected.as_path()), "{given}");
    }
    let refusal = confinement.existing("src/main.act/").expect_err("a file is not a directory");
    assert!(refusal.0.contains("ends with a separator, but it is a file"), "{}", refusal.0);
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[test]
fn an_existing_path_inside_the_root_resolves_to_its_canonical_path() {
    let (root, confinement) = confined("existing");
    let expected = fs::canonicalize(root.join("inside/src/main.act")).expect("canonical");
    for given in ["src/main.act", "./src/../src/main.act", "src/main.act/"] {
        let resolved = confinement.existing(given);
        if given.ends_with('/') {
            assert!(resolved.is_err(), "a file is not a directory: {given}");
        } else {
            assert_eq!(resolved.as_deref(), Ok(expected.as_path()), "{given}");
        }
    }
    assert_eq!(
        confinement.existing(&expected.display().to_string()).as_deref(),
        Ok(expected.as_path())
    );
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[test]
fn a_path_that_leaves_the_root_is_refused_whether_it_exists_or_not() {
    let (root, confinement) = confined("leaves");
    for given in
        ["../secret.act", "../nothing.act", "src/../../secret.act", "../inside/../secret.act"]
    {
        let refusal = confinement.existing(given).expect_err(given);
        assert!(refusal.0.contains("outside the server root"), "{given}: {}", refusal.0);
        assert!(refusal.0.contains(&format!("`{given}`")), "{}", refusal.0);
    }
    let absolute = root.join("secret.act").display().to_string();
    let refusal = confinement.existing(&absolute).expect_err("absolute");
    assert!(refusal.0.contains("outside the server root"), "{}", refusal.0);
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[test]
fn a_path_inside_the_root_that_does_not_exist_is_not_called_outside() {
    let (root, confinement) = confined("missing");
    let refusal = confinement.existing("src/nothing.act").expect_err("missing");
    assert!(refusal.0.contains("does not exist"), "{}", refusal.0);
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[test]
fn an_unsaved_file_may_be_new_in_a_directory_inside_the_root() {
    let (root, confinement) = confined("unsaved-new");
    let resolved = confinement.unsaved_file("src/new.act").expect("a new file");
    let expected = fs::canonicalize(root.join("inside/src")).expect("canonical").join("new.act");
    assert_eq!(resolved, expected);
    let refusal = confinement.unsaved_file("nowhere/new.act").expect_err("no directory");
    assert!(refusal.0.contains("does not exist"), "{}", refusal.0);
    let refusal = confinement.unsaved_file("../new.act").expect_err("outside");
    assert!(refusal.0.contains("outside the server root"), "{}", refusal.0);
    assert!(!root.join("inside/src/new.act").exists(), "resolving creates nothing");
    fs::remove_dir_all(&root).expect("remove the directory");
}

#[cfg(unix)]
#[test]
fn a_link_that_leads_outside_is_refused_and_a_link_that_stays_inside_is_followed() {
    let (root, confinement) = confined("links");
    std::os::unix::fs::symlink(root.join("secret.act"), root.join("inside/src/out.act"))
        .expect("link outside");
    std::os::unix::fs::symlink(root.join("inside/src/main.act"), root.join("inside/src/in.act"))
        .expect("link inside");
    std::os::unix::fs::symlink(root.join("nothing.act"), root.join("inside/src/dangling.act"))
        .expect("dangling link");
    assert!(confinement.existing("src/out.act").expect_err("outside").0.contains("outside"));
    assert!(confinement.unsaved_file("src/out.act").expect_err("outside").0.contains("outside"));
    assert!(confinement.unsaved_file("src/dangling.act").is_err(), "a dangling link is refused");
    let followed = confinement.existing("src/in.act").expect("inside");
    assert_eq!(followed, fs::canonicalize(root.join("inside/src/main.act")).expect("canonical"));
    fs::remove_dir_all(&root).expect("remove the directory");
}
