//! BUG-0194: a manifest or a lockfile that does not load is published on its own
//! file, and the documents of the package show no follow-on error.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, run_lsp, temp_root};

const BUILD: &str = "[build]\ntarget = \"host\"\nprofile = \"debug\"\nruntime = \"std\"\n";
const MAIN: &str = "import old;\n\n\"\"\"Calls the frame.\"\"\"\nverb main() -> Int {\n    return old::frame(length: abs 1);\n}\n";

fn project(dependencies: &str, library: bool, lock: Option<&str>) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = temp_root().with_file_name(format!(
        "actus-lsp-manifest-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    };
    write(
        "Actus.toml",
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[dependencies]\n{dependencies}\n{BUILD}"
        ),
    );
    write("src/main.act", MAIN);
    let kind = if library { "kind = \"library\"\n" } else { "entry = \"main\"\n" };
    write(
        "deps/old/Actus.toml",
        &format!(
            "[package]\nname = \"old\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n{kind}\n{BUILD}"
        ),
    );
    write("deps/old/src/old/old.act", "open body;\n");
    write(
        "deps/old/src/old/body.act",
        "\"\"\"Frame.\"\"\"\nopen verb frame(abs length: Int) -> Int { return length + 1; }\n",
    );
    if library {
        write("deps/old/src/lib.act", "open old;\n");
    }
    if let Some(lock) = lock {
        write("Actus.lock", lock);
    }
    root
}

/// The diagnostics published for each URI of a session that opens `path`:
/// `(file name, codes, messages)` in publication order.
fn published(path: &Path) -> Vec<(String, Vec<String>, Vec<String>)> {
    let text = fs::read_to_string(path).expect("read the document");
    let stdout = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(path),"version":1,"text":text}}}),
        json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    stdout
        .split("Content-Length: ")
        .skip(1)
        .filter_map(|frame| frame.split_once("\r\n\r\n"))
        .filter_map(|(_, body)| serde_json::from_str::<Value>(body).ok())
        .filter(|message| message["method"] == "textDocument/publishDiagnostics")
        .map(|message| {
            let uri = message["params"]["uri"].as_str().expect("uri");
            let diagnostics = message["params"]["diagnostics"].as_array().expect("diagnostics");
            (
                uri.rsplit('/').next().expect("file name").to_owned(),
                diagnostics
                    .iter()
                    .map(|d| d["code"].as_str().unwrap_or_default().to_owned())
                    .collect(),
                diagnostics
                    .iter()
                    .map(|d| d["message"].as_str().unwrap_or_default().to_owned())
                    .collect(),
            )
        })
        .collect()
}

fn diagnostics_of<'a>(
    published: &'a [(String, Vec<String>, Vec<String>)],
    file: &str,
) -> Vec<&'a (String, Vec<String>, Vec<String>)> {
    published.iter().filter(|entry| entry.0 == file).collect()
}

/// BUG-0194, REQ-DIAG-0016
///
/// A path dependency that is no library fails the manifest: the failure is on
/// `Actus.toml`, and `main.act` has no error for the import that follows from it.
#[test]
fn a_manifest_failure_is_published_on_the_manifest_and_not_on_the_source() {
    let root = project("old = { path = \"deps/old\" }\n", false, None);
    let all = published(&root.join("src/main.act"));
    let manifest = diagnostics_of(&all, "Actus.toml");
    assert!(
        manifest
            .iter()
            .any(|entry| entry.1 == ["E1800"] && entry.2[0].contains("is not a library")),
        "{all:?}"
    );
    let source = diagnostics_of(&all, "main.act");
    assert!(source.iter().all(|entry| entry.1.is_empty()), "{all:?}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0194, REQ-DIAG-0016
#[test]
fn a_dependency_key_that_is_no_module_name_is_published_on_the_manifest() {
    let root = project("my-wire = { path = \"deps/old\" }\n", true, None);
    let all = published(&root.join("src/main.act"));
    let manifest = diagnostics_of(&all, "Actus.toml");
    assert!(
        manifest.iter().any(|entry| entry
            .2
            .iter()
            .any(|message| message.contains("must be a valid module name"))),
        "{all:?}"
    );
    assert!(diagnostics_of(&all, "main.act").iter().all(|entry| entry.1.is_empty()), "{all:?}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0194, REQ-DIAG-0016
///
/// A lockfile that does not match the manifest is published on `Actus.lock`.
#[test]
fn an_out_of_date_lockfile_is_published_on_the_lockfile() {
    let lock = "lockfile_version = 4\nruntime = \"std\"\npackage = []\n";
    let root = project("old = { path = \"deps/old\" }\n", true, Some(lock));
    let all = published(&root.join("src/main.act"));
    let lockfile = diagnostics_of(&all, "Actus.lock");
    assert!(
        lockfile.iter().any(|entry| entry.1 == ["E1800"] && entry.2[0].contains("out of date")),
        "{all:?}"
    );
    assert!(diagnostics_of(&all, "main.act").iter().all(|entry| entry.1.is_empty()), "{all:?}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0194, REQ-DIAG-0016
///
/// A manifest that loads publishes nothing on `Actus.toml`.
#[test]
fn a_manifest_that_loads_publishes_nothing_on_the_manifest() {
    let root = project("old = { path = \"deps/old\" }\n", true, None);
    let all = published(&root.join("src/main.act"));
    assert!(diagnostics_of(&all, "Actus.toml").iter().all(|entry| entry.1.is_empty()), "{all:?}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0194, REQ-DIAG-0017
///
/// A manifest the client opens is no program: it gets no parse error.
#[test]
fn a_manifest_opened_in_the_server_is_not_analyzed_as_actus_source() {
    let root = project("old = { path = \"deps/old\" }\n", true, None);
    let all = published(&root.join("Actus.toml"));
    assert!(all.iter().all(|entry| entry.1.is_empty()), "{all:?}");
    let _ = fs::remove_dir_all(root);
}
