//! BUG-0181, BUG-0180: the language server analyzes a document of a package
//! the way `actus check` does, and answers the semantic queries from that same
//! analysis, so the editor and the command line agree on one program.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, response_with_id, run_lsp, temp_root};

const MANIFEST: &str =
    "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LOCKFILE: &str = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";
const MAIN: &str = "import { m };\nverb main() -> Int {\n    erg from_main: Int = m::run();\n    return from_main;\n}\n";
const CODEC: &str = "import { config };\nverb store(abs value: u32) -> u32 { return value + 1u32; }\nopen verb run() -> Int {\n    erg result: u32 = store(value: abs config::MAGIC);\n    erg source: u32 = result;\n    abs view = ref source;\n    return result as Int;\n}\n";

fn package(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root =
        temp_root().with_file_name(format!("actus-lsp-package-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    };
    write("Actus.toml", MANIFEST);
    write("Actus.lock", LOCKFILE);
    for (path, text) in files {
        write(path, text);
    }
    root
}

/// The package of BUG-0180: module `m` passes a constant of module `config`
/// as an `abs` scalar argument.
fn constant_package(name: &str) -> PathBuf {
    package(
        name,
        &[
            ("src/main.act", MAIN),
            ("src/m/m.act", "open codec;\n"),
            ("src/m/codec.act", CODEC),
            ("src/config/config.act", "open values;\n"),
            ("src/config/values.act", "open const MAGIC: u32 = 7u32;\n"),
        ],
    )
}

/// The package of BUG-0181: file `b/g.act` of the non-root module `b` calls
/// `seven`, which only a plain import of module `a` could supply.
fn plain_import_package(name: &str) -> PathBuf {
    package(
        name,
        &[
            ("src/main.act", "import { b };\nverb main() -> Int { return b::via_b(); }\n"),
            ("src/a/a.act", "open f;\n"),
            ("src/a/f.act", "open verb seven() -> Int { return 7; }\n"),
            ("src/b/b.act", "open g;\n"),
            ("src/b/g.act", "import { a };\nopen verb via_b() -> Int { return seven(); }\n"),
        ],
    )
}

/// The package of BUG-0183: `p/h.act` imports `std::io` and the file
/// `p/c/f.act` of the child module `p::c` calls `buffer_size` unqualified.
fn std_import_package(name: &str) -> PathBuf {
    let root = package(
        name,
        &[
            (
                "src/main.act",
                "import { p, p::c };\nverb main() -> Int { erg z = p::zero(); return c::size_of_fresh() + z; }\n",
            ),
            ("src/p/p.act", "open h;\nopen c;\n"),
            ("src/p/h.act", "import std::io;\nopen verb zero() -> Int { return 0; }\n"),
            ("src/p/c/c.act", "open f;\n"),
            (
                "src/p/c/f.act",
                "open verb size_of_fresh() -> Int {\n    erg bytes = Buffer[4];\n    erg result = buffer_size(buffer: abs bytes);\n    return case dat result { Result.Ok(n) => n, Result.Err(_) => 1, };\n}\n",
            ),
        ],
    );
    fs::write(root.join("Actus.toml"), format!("{MANIFEST}\n[build]\nruntime = \"std\"\n"))
        .expect("write std runtime manifest");
    let lock = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("lock")
        .current_dir(&root)
        .output()
        .expect("run actus lock");
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    root
}

fn open(path: &Path, version: i64, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(path),"version":version,"text":text}}})
}

fn change(path: &Path, version: i64, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":file_uri(path),"version":version},"contentChanges":[{"text":text}]}})
}

fn query(id: i64, method: &str, path: &Path, version: i64) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":{"textDocument":{"uri":file_uri(path),"version":version}}})
}

/// The whole output of a session that runs `messages` after the handshake.
fn session(messages: &[Value]) -> String {
    let mut all = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"initializationOptions":{"actus":{"capabilities":["memoryGraph"]}}}}),
    ];
    all.extend(messages.iter().cloned());
    all.push(json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}));
    all.push(json!({"jsonrpc":"2.0","method":"exit","params":null}));
    run_lsp(all)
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

fn publications_of<'a>(publications: &'a [Value], path: &Path) -> Vec<&'a Value> {
    let uri = file_uri(path);
    publications.iter().filter(|params| params["uri"] == uri).collect()
}

fn diagnostics_of(stdout: &str, path: &Path) -> Vec<Value> {
    let publications = published(stdout);
    let last = publications_of(&publications, path)
        .last()
        .map(|params| params["diagnostics"].clone())
        .unwrap_or_else(|| panic!("nothing published for {path:?}"));
    last.as_array().expect("diagnostics array").clone()
}

fn check_stderr(root: &Path, file: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", file])
        .current_dir(root)
        .output()
        .expect("run actus check");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// BUG-0181, REQ-DIAG-0014, REQ-MOD-0001, REQ-MOD-0002
#[test]
fn a_name_only_a_plain_import_supplies_is_rejected_with_the_diagnostic_of_check() {
    let root = plain_import_package("plain-import");
    let file = root.join("src/b/g.act");
    let text = fs::read_to_string(&file).expect("read g.act");
    let stdout = session(&[open(&file, 1, &text)]);
    let found = diagnostics_of(&stdout, &file);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["code"], "E1119", "{found:?}");
    let message = found[0]["message"].as_str().expect("message");
    assert!(
        message
            .contains("`seven` is exported by module `a`, which module `b` imports without `open`"),
        "{message}"
    );
    let range = &found[0]["range"]["start"];
    assert_eq!(*range, json!({"line":1,"character":34}), "{found:?}");
    // The command line reports the same diagnostic for the same file.
    let cli = check_stderr(&root, "src/b/g.act");
    let first = message.lines().next().expect("first line");
    assert!(cli.contains(first), "check: {cli}\nserver: {first}");
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0179, REQ-DIAG-0014, REQ-MOD-0002
#[test]
fn a_nested_type_argument_that_only_a_plain_import_supplies_is_ranged_at_its_spelling() {
    let g = "import { a };\nverb ok() {\n    erg x = Result[Int, Option[Fault]].Ok(1);\n    drop(x);\n}\nopen verb via_b() -> Int { return 0; }\n";
    let root = package(
        "type-argument-span",
        &[
            ("src/main.act", "import { b };\nverb main() -> Int { return b::via_b(); }\n"),
            ("src/a/a.act", "open fault;\n"),
            ("src/a/fault.act", "open enum Fault { Bad, }\n"),
            ("src/b/b.act", "open g;\n"),
            ("src/b/g.act", g),
        ],
    );
    let file = root.join("src/b/g.act");
    let stdout = session(&[open(&file, 1, g)]);
    let found = diagnostics_of(&stdout, &file);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["code"], "E1119", "{found:?}");
    let range = &found[0]["range"];
    assert_eq!(range["start"], json!({"line":2,"character":31}), "{found:?}");
    assert_eq!(range["end"], json!({"line":2,"character":36}), "{found:?}");
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0180, REQ-DIAG-0014, REQ-COPY-0018
#[test]
fn an_abs_scalar_argument_that_is_a_constant_of_another_module_is_accepted() {
    let root = constant_package("abs-constant");
    let file = root.join("src/m/codec.act");
    let stdout = session(&[open(&file, 1, CODEC)]);
    assert_eq!(diagnostics_of(&stdout, &file), Vec::<Value>::new());
    assert!(check_stderr(&root, "src/m/codec.act").is_empty());
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0181, REQ-DIAG-0015
#[test]
fn the_semantic_model_of_a_package_file_holds_the_bindings_of_that_file_only() {
    let root = constant_package("semantic-model");
    let file = root.join("src/m/codec.act");
    let stdout = session(&[open(&file, 1, CODEC), query(2, "actus/semanticModel", &file, 1)]);
    let model = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(model["state"], "available", "{model}");
    let bindings = model["bindings"].as_array().expect("bindings");
    let names: Vec<&str> = bindings.iter().filter_map(|binding| binding["name"].as_str()).collect();
    assert_eq!(names, ["value", "result", "source", "view"], "{model}");
    // Ranges are in the text of this file: `result` is declared on line 4.
    let result = bindings.iter().find(|binding| binding["name"] == "result").expect("result");
    assert_eq!(result["range"]["start"]["line"], 3, "{result}");
    assert!(!names.contains(&"from_main"), "the entry file's bindings are not in the model");
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0181, REQ-DIAG-0015, REQ-OWN-0082
#[test]
fn the_memory_graph_of_a_package_file_carries_the_ownership_history() {
    let root = constant_package("memory-graph");
    let file = root.join("src/m/codec.act");
    let stdout = session(&[open(&file, 1, CODEC), query(2, "actus/memoryGraph", &file, 1)]);
    let graph = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(graph["state"], "available", "{graph}");
    let history: Vec<&str> = graph["transitions"]
        .as_array()
        .expect("transitions")
        .iter()
        .filter(|entry| entry["source"] == "ownership-history")
        .filter_map(|entry| entry["kind"].as_str())
        .collect();
    assert!(history.contains(&"frozen") && history.contains(&"released"), "{history:?}");
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0181, REQ-DIAG-0015
#[test]
fn the_queries_of_a_package_that_does_not_check_say_why_there_is_no_model() {
    let root = constant_package("unavailable");
    let file = root.join("src/m/codec.act");
    let broken = CODEC.replace("store(value: abs", "missing_verb(value: abs");
    let stdout = session(&[
        open(&file, 1, &broken),
        query(2, "actus/semanticModel", &file, 1),
        query(3, "actus/memoryGraph", &file, 1),
    ]);
    let model = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(model["state"], "invalid", "{model}");
    let reason = model["reason"].as_str().expect("reason");
    assert!(reason.contains("E1069") && reason.contains("missing_verb"), "{reason}");
    let graph = response_with_id(&stdout, 3)["result"].clone();
    assert_ne!(graph["state"], "available", "{graph}");
    assert_eq!(graph["reason"], model["reason"], "{graph}");
    assert_eq!(graph["transitions"], json!([]));
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0181, REQ-DIAG-0015
#[test]
fn an_edit_of_another_file_of_the_package_changes_the_model_of_the_opened_one() {
    let root = constant_package("sibling-edit");
    let file = root.join("src/m/codec.act");
    let values = root.join("src/config/values.act");
    let stdout = session(&[
        open(&file, 1, CODEC),
        open(&values, 1, "open const MAGIC: u32 = 7u32;\n"),
        query(2, "actus/semanticModel", &file, 1),
        change(&values, 2, "open const MAGIC: bool = true;\n"),
        query(3, "actus/semanticModel", &file, 1),
    ]);
    assert_eq!(response_with_id(&stdout, 2)["result"]["state"], "available");
    let after = response_with_id(&stdout, 3)["result"].clone();
    assert_ne!(after["state"], "available", "the model was read from a stale analysis: {after}");
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0181, REQ-DIAG-0014
#[test]
fn an_opened_file_whose_sibling_fails_still_gets_a_publication_for_its_own_uri() {
    let root = package(
        "failing-sibling",
        &[
            ("src/main.act", "import { m };\nverb main() -> Int { return m::fine(); }\n"),
            ("src/m/m.act", "open fine;\nopen broken;\n"),
            ("src/m/fine.act", "open verb fine() -> Int { return 1; }\n"),
            ("src/m/broken.act", "open verb broken() -> Int { return missing_verb(); }\n"),
        ],
    );
    let fine = root.join("src/m/fine.act");
    let broken = root.join("src/m/broken.act");
    let stdout = session(&[open(&fine, 1, "open verb fine() -> Int { return 1; }\n")]);
    let publications = published(&stdout);
    assert!(
        !publications_of(&publications, &fine).is_empty(),
        "no publication for the opened file"
    );
    let on_broken = diagnostics_of(&stdout, &broken);
    assert_eq!(on_broken.len(), 1, "{on_broken:?}");
    assert_eq!(on_broken[0]["code"], "E1069");
    let _ = fs::remove_dir_all(&root);
}

/// BUG-0183, REQ-MOD-0005, REQ-DIAG-0014
#[test]
fn a_name_only_an_import_of_the_parent_module_supplies_is_rejected_like_check() {
    let root = std_import_package("std-parent-import");
    let file = root.join("src/p/c/f.act");
    let text = fs::read_to_string(&file).expect("read f.act");
    let stdout = session(&[open(&file, 1, &text)]);
    let found = diagnostics_of(&stdout, &file);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["code"], "E1119", "{found:?}");
    let message = found[0]["message"].as_str().expect("message");
    assert!(
        message.contains(
            "`buffer_size` is imported by module `p`, not by `p::c`; imports are not inherited"
        ),
        "{message}"
    );
    assert_eq!(found[0]["range"]["start"], json!({"line":2,"character":17}), "{found:?}");
    let cli = check_stderr(&root, "src/p/c/f.act");
    let first = message.lines().next().expect("first line");
    assert!(cli.contains(first), "check: {cli}\nserver: {first}");
    let _ = fs::remove_dir_all(&root);
}
