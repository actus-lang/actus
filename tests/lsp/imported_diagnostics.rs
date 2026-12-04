//! BUG-0175: a failure found in a file other than the opened one is published
//! on the file it belongs to, with its range computed from that file's text.
//! The opened file gets one error at the import declaration that reaches it.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, run_lsp, temp_root};

const FAILING: &str = "\"\"\"\nDocs line one.\nDocs line two.\n\"\"\"\nopen verb broken() -> Int {\n    return missing_verb();\n}\n";
const FIXED: &str = "\"\"\"\nDocs line one.\nDocs line two.\n\"\"\"\nopen verb broken() -> Int {\n    return 1;\n}\n";
const OPENED: &str = "import {\n    t,\n    open t::pipelines,\n};\n\n\"\"\"\nA documented verb with a long docstring\nthat spans lines in the opened file.\n\"\"\"\nopen verb use_it() -> Int {\n    return broken();\n}\n";

struct Package {
    root: PathBuf,
    opened: PathBuf,
    failing: PathBuf,
    facade: PathBuf,
}

/// Module `t` with two child modules: `t::pipelines`, whose file `p.act` has
/// a semantic error, and `t::transport`, whose file `f.act` imports it. The
/// child modules of one unit are analyzed together, so the error of `p.act`
/// is found when `f.act` is opened.
fn package() -> Package {
    let root = temp_root();
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    };
    write(
        "Actus.toml",
        "[package]\nname = \"imported\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    );
    write("src/main.act", "import { open t };\n\nverb main() -> Int {\n    return 0;\n}\n");
    write("src/t/t.act", "open pipelines;\nopen transport;\n");
    write("src/t/pipelines/pipelines.act", "open p;\n");
    write("src/t/pipelines/p.act", FAILING);
    write("src/t/transport/transport.act", "open f;\n");
    write("src/t/transport/f.act", OPENED);
    Package {
        opened: root.join("src/t/transport/f.act"),
        failing: root.join("src/t/pipelines/p.act"),
        facade: root.join("src/t/pipelines/pipelines.act"),
        root,
    }
}

fn session(messages: &[Value]) -> Vec<Value> {
    let mut all = vec![json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})];
    all.extend(messages.iter().cloned());
    all.push(json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}));
    all.push(json!({"jsonrpc":"2.0","method":"exit","params":null}));
    published(&run_lsp(all))
}

fn open(path: &Path, version: i64, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(path),"version":version,"text":text}}})
}

fn change(path: &Path, version: i64, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":file_uri(path),"version":version},"contentChanges":[{"text":text}]}})
}

fn close(path: &Path) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":file_uri(path)}}})
}

/// The `publishDiagnostics` parameters of the output, in order.
fn published(stdout: &str) -> Vec<Value> {
    stdout
        .split("Content-Length: ")
        .skip(1)
        .filter_map(|frame| frame.split_once("\r\n\r\n"))
        .filter_map(|(_, body)| serde_json::from_str::<Value>(body).ok())
        .filter(|message| message["method"] == "textDocument/publishDiagnostics")
        .map(|message| message["params"].clone())
        .collect()
}

fn of<'a>(publications: &'a [Value], path: &Path) -> Vec<&'a Value> {
    let uri = file_uri(path);
    publications.iter().filter(|params| params["uri"] == uri).collect()
}

fn last<'a>(publications: &'a [Value], path: &Path) -> &'a Value {
    of(publications, path).last().unwrap_or_else(|| panic!("nothing published for {path:?}"))
}

fn diagnostics(params: &Value) -> &Vec<Value> {
    params["diagnostics"].as_array().expect("diagnostics array")
}

/// BUG-0175
#[test]
fn an_error_in_an_imported_file_is_published_on_that_file() {
    let package = package();
    let publications = session(&[open(&package.opened, 1, OPENED)]);
    let on_failing = diagnostics(last(&publications, &package.failing));
    assert_eq!(on_failing.len(), 1, "{publications:?}");
    let error = &on_failing[0];
    assert_eq!(error["code"], "E1069");
    assert_eq!(error["range"]["start"], json!({"line":5,"character":11}), "{error}");
    let message = error["message"].as_str().expect("message");
    assert!(message.contains("at 6:12"), "{message}");
    assert!(message.contains("missing_verb"), "{message}");
    let _ = fs::remove_dir_all(&package.root);
}

/// BUG-0175
#[test]
fn the_opened_file_gets_only_the_import_site_diagnostic_with_the_real_location() {
    let package = package();
    let publications = session(&[open(&package.opened, 1, OPENED)]);
    let on_opened = diagnostics(last(&publications, &package.opened));
    assert_eq!(on_opened.len(), 1, "{publications:?}");
    let site = &on_opened[0];
    assert_eq!((site["code"].clone(), site["severity"].clone()), (json!("E1069"), json!(1)));
    // `open t::pipelines,` is the third line of the opened file.
    assert_eq!(site["range"]["start"]["line"], 2, "{site}");
    let message = site["message"].as_str().expect("message");
    assert!(message.contains("error in imported module `t::pipelines`: unknown verb"), "{message}");
    assert!(message.contains("(src/t/pipelines/p.act:6:12)"), "{message}");
    let related = &site["relatedInformation"][0]["location"];
    assert_eq!(related["uri"], file_uri(&package.failing));
    assert_eq!(related["range"]["start"], json!({"line":5,"character":11}));
    let _ = fs::remove_dir_all(&package.root);
}

/// BUG-0175
#[test]
fn a_facade_gets_the_import_site_diagnostic_at_the_open_line_of_the_failing_sibling() {
    let package = package();
    let facade_text = "\"\"\"Facade of the pipelines.\"\"\"\nopen p;\n";
    let publications = session(&[open(&package.facade, 1, facade_text)]);
    let on_facade = diagnostics(last(&publications, &package.facade));
    assert_eq!(on_facade.len(), 1, "{publications:?}");
    assert_eq!(on_facade[0]["range"]["start"], json!({"line":1,"character":0}));
    let message = on_facade[0]["message"].as_str().expect("message");
    assert!(message.contains("(src/t/pipelines/p.act:6:12)"), "{message}");
    assert_eq!(diagnostics(last(&publications, &package.failing)).len(), 1);
    let _ = fs::remove_dir_all(&package.root);
}

/// BUG-0175
#[test]
fn fixing_the_imported_file_clears_its_diagnostics_and_the_import_site() {
    let package = package();
    let publications = session(&[
        open(&package.opened, 1, OPENED),
        open(&package.failing, 1, FAILING),
        change(&package.failing, 2, FIXED),
    ]);
    assert!(diagnostics(last(&publications, &package.failing)).is_empty(), "{publications:?}");
    assert!(diagnostics(last(&publications, &package.opened)).is_empty(), "{publications:?}");
    let _ = fs::remove_dir_all(&package.root);
}

/// BUG-0175
#[test]
fn opening_the_fixed_text_of_the_imported_file_analyzes_the_opened_file_again() {
    let package = package();
    let publications = session(&[
        open(&package.opened, 1, OPENED),
        // The open text replaces the failing text on disk.
        open(&package.failing, 1, FIXED),
    ]);
    let on_failing = of(&publications, &package.failing);
    assert_eq!(diagnostics(on_failing[0]).len(), 1, "{publications:?}");
    assert!(diagnostics(last(&publications, &package.failing)).is_empty(), "{publications:?}");
    assert!(diagnostics(last(&publications, &package.opened)).is_empty(), "{publications:?}");
    let _ = fs::remove_dir_all(&package.root);
}

/// BUG-0175
#[test]
fn an_error_inside_the_opened_file_stays_on_it_without_an_import_site() {
    let package = package();
    let publications = session(&[open(&package.failing, 1, FAILING)]);
    assert_eq!(publications.len(), 1, "{publications:?}");
    let on_opened = diagnostics(last(&publications, &package.failing));
    assert_eq!(on_opened.len(), 1);
    assert_eq!(on_opened[0]["range"]["start"], json!({"line":5,"character":11}));
    assert!(on_opened[0].get("relatedInformation").is_none(), "{}", on_opened[0]);
    assert!(!on_opened[0]["message"].as_str().expect("message").contains("imported module"));
    let _ = fs::remove_dir_all(&package.root);
}

/// BUG-0175
#[test]
fn closing_the_opened_file_clears_the_files_it_published_on() {
    let package = package();
    let publications = session(&[open(&package.opened, 1, OPENED), close(&package.opened)]);
    let on_failing = of(&publications, &package.failing);
    assert_eq!(on_failing.len(), 2, "{publications:?}");
    assert!(diagnostics(on_failing[1]).is_empty());
    assert!(diagnostics(last(&publications, &package.opened)).is_empty());
    assert!(last(&publications, &package.opened)["version"].is_null());
    let _ = fs::remove_dir_all(&package.root);
}

/// BUG-0175
#[test]
fn an_imported_file_is_cleared_only_when_the_last_document_that_produced_it_closes() {
    let package = package();
    let publications = session(&[
        open(&package.opened, 1, OPENED),
        open(&package.failing, 1, FAILING),
        close(&package.failing),
    ]);
    // The open document of the failing file still reports its own error; the
    // import-site diagnostic of the other document keeps the error shown.
    assert_eq!(diagnostics(last(&publications, &package.failing)).len(), 1, "{publications:?}");
    let publications = session(&[
        open(&package.opened, 1, OPENED),
        open(&package.failing, 1, FAILING),
        close(&package.failing),
        close(&package.opened),
    ]);
    assert!(diagnostics(last(&publications, &package.failing)).is_empty(), "{publications:?}");
    let _ = fs::remove_dir_all(&package.root);
}
