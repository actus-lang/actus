//! BUG-0184: Go to Definition and completion in the files of a package. A
//! verb is found where the package declares it, below its call site or in a
//! sibling file of the directory module, and completion keeps offering the
//! names of the program while the line being typed does not parse.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, position_after, response_with_id, run_lsp, temp_root};

const MANIFEST: &str =
    "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LOCKFILE: &str = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";

fn package(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root =
        temp_root().with_file_name(format!("actus-lsp-navigation-{name}-{}", std::process::id()));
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

/// The position right after the first `marker` of `source`: where the cursor
/// stands once the marker is typed.
fn cursor_after(source: &str, marker: &str) -> Value {
    let offset = source.find(marker).expect("marker in source") + marker.len();
    let line = source[..offset].bytes().filter(|byte| *byte == b'\n').count();
    let line_start = source[..offset].rfind('\n').map_or(0, |index| index + 1);
    json!({"line":line,"character":offset - line_start})
}

fn open(path: &Path, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(path),"version":1,"text":text}}})
}

fn request(id: i64, method: &str, path: &Path, position: &Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":{"textDocument":{"uri":file_uri(path)},"position":position}})
}

/// Asserts that `actus check` accepts `file` of the package at `root`, so a
/// test of the package facts runs on a package that checks.
fn assert_package_checks(root: &Path, file: &str) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", file])
        .current_dir(root)
        .output()
        .expect("run actus check");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// The whole output of a session that runs `messages` after the handshake.
fn session(messages: &[Value]) -> String {
    let mut all = vec![json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})];
    all.extend(messages.iter().cloned());
    all.push(json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}));
    all.push(json!({"jsonrpc":"2.0","method":"exit","params":null}));
    run_lsp(all)
}

fn labels(response: &Value) -> Vec<String> {
    response["result"]
        .as_array()
        .expect("completion items")
        .iter()
        .filter_map(|item| item["label"].as_str().map(str::to_owned))
        .collect()
}

/// BUG-0184
///
/// A verb declared below its call site is found.
#[test]
fn definition_finds_a_verb_declared_below_the_call_site() {
    let main = "verb main() -> Int { return helper(); }\nverb helper() -> Int { return 1; }\n";
    let root = package("below", &[("src/main.act", main)]);
    let path = root.join("src/main.act");
    let stdout = session(&[
        open(&path, main),
        request(2, "textDocument/definition", &path, &position_after(main, "return helper")),
    ]);
    let result = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(result["uri"], file_uri(&path), "{result}");
    assert_eq!(result["range"]["start"], json!({"line":1,"character":5}), "{result}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0184
///
/// A verb declared in a sibling file of the directory module is
/// found without an import.
#[test]
fn definition_finds_a_verb_declared_in_a_sibling_file_of_the_module() {
    let codec = "open verb run() -> u32 {\n    erg result: u32 = store(value: abs 1u32);\n    return result;\n}\n";
    let store = "verb store(abs value: u32) -> u32 { return value + 1u32; }\n";
    let root = package(
        "sibling",
        &[
            (
                "src/main.act",
                "import { m };\nverb main() -> Int {\n    erg got: u32 = m::run();\n    return got as Int;\n}\n",
            ),
            ("src/m/m.act", "open codec;\n"),
            ("src/m/codec.act", codec),
            ("src/m/store.act", store),
        ],
    );
    assert_package_checks(&root, "src/m/codec.act");
    let path = root.join("src/m/codec.act");
    let stdout = session(&[
        open(&path, codec),
        request(2, "textDocument/definition", &path, &position_after(codec, "= store")),
    ]);
    let result = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(result["uri"], file_uri(&root.join("src/m/store.act")), "{result}");
    assert_eq!(result["range"]["start"], json!({"line":0,"character":5}), "{result}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0184
///
/// A local binding in scope wins over a top-level declaration of
/// the same name, wherever the top-level one is written.
#[test]
fn a_local_binding_shadows_a_top_level_declaration_for_definition() {
    let main = "verb main() -> Int {\n    erg helper: Int = 2;\n    return helper;\n}\nverb helper() -> Int { return 1; }\n";
    let root = package("shadow", &[("src/main.act", main)]);
    let path = root.join("src/main.act");
    let stdout = session(&[
        open(&path, main),
        request(2, "textDocument/definition", &path, &position_after(main, "return helper")),
    ]);
    let result = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(result["range"]["start"], json!({"line":1,"character":8}), "{result}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0184
///
/// Completion is requested by `:` and `.` as well as by the first
/// letter of a type.
#[test]
fn initialize_advertises_the_colon_and_the_dot_as_completion_triggers() {
    let stdout = session(&[]);
    let triggers = response_with_id(&stdout, 1)["result"]["capabilities"]["completionProvider"]
        ["triggerCharacters"]
        .clone();
    let triggers = triggers.as_array().expect("trigger characters");
    assert!(triggers.contains(&json!(":")), "{triggers:?}");
    assert!(triggers.contains(&json!(".")), "{triggers:?}");
}

/// BUG-0184
///
/// The public items of an imported module are offered after
/// `module::` on a line that is not finished, inside a verb body.
#[test]
fn completion_after_a_module_separator_survives_an_unfinished_line() {
    let main = "import { adapters };\nverb main() -> Int {\n    erg kept: Int = 1;\n    adapters::\n    return kept;\n}\n";
    let root = package(
        "unfinished",
        &[
            ("src/main.act", main),
            ("src/adapters/adapters.act", "open api;\n"),
            (
                "src/adapters/api.act",
                "open verb ping() -> Int { return 1; }\nverb hidden() -> Int { return 2; }\n",
            ),
        ],
    );
    let path = root.join("src/main.act");
    let stdout = session(&[
        open(&path, main),
        request(2, "textDocument/completion", &path, &cursor_after(main, "adapters::")),
    ]);
    let found = labels(&response_with_id(&stdout, 2));
    assert!(found.contains(&"ping".to_owned()), "{found:?}");
    assert!(!found.contains(&"hidden".to_owned()), "{found:?}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0184
///
/// In a package that checks, completion offers the parameters and
/// the local bindings of the verb around the cursor and the verbs of the
/// sibling files of its module.
#[test]
fn completion_in_a_package_offers_the_bindings_and_the_sibling_verbs() {
    let codec = "open verb run(abs seed: u32) -> u32 {\n    erg total: u32 = store(value: abs seed);\n    return total;\n}\nverb other(abs unrelated: u32) -> u32 { return store(value: abs unrelated); }\n";
    let store = "verb store(abs value: u32) -> u32 { return value + 1u32; }\n";
    let root = package(
        "package-completion",
        &[
            (
                "src/main.act",
                "import { m };\nverb main() -> Int {\n    erg got: u32 = m::run(seed: abs 3u32);\n    return got as Int;\n}\n",
            ),
            ("src/m/m.act", "open codec;\n"),
            ("src/m/codec.act", codec),
            ("src/m/store.act", store),
        ],
    );
    assert_package_checks(&root, "src/m/codec.act");
    let path = root.join("src/m/codec.act");
    let stdout = session(&[
        open(&path, codec),
        request(2, "textDocument/completion", &path, &cursor_after(codec, "return ")),
    ]);
    let response = response_with_id(&stdout, 2);
    let found = labels(&response);
    let seed = response["result"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["label"] == "seed"))
        .expect("parameter item");
    let detail = seed["detail"].as_str().expect("detail");
    assert!(detail.starts_with("abs seed: u32 ["), "the package facts describe it: {detail}");
    for expected in ["seed", "total", "store"] {
        assert!(found.contains(&expected.to_owned()), "{expected} missing: {found:?}");
    }
    assert!(!found.contains(&"unrelated".to_owned()), "{found:?}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0184
///
/// `Enum.` offers the variants of the enum, on a line that is not
/// finished.
#[test]
fn completion_after_a_dot_on_an_enum_offers_its_variants() {
    let source = "enum Mode { Idle, Busy, }\nverb main() -> Int {\n    erg mode: Mode = Mode.\n    return 0;\n}\n";
    let root = package("enum-variants", &[("src/main.act", source)]);
    let path = root.join("src/main.act");
    let stdout = session(&[
        open(&path, source),
        request(2, "textDocument/completion", &path, &cursor_after(source, "= Mode.")),
    ]);
    let found = labels(&response_with_id(&stdout, 2));
    assert_eq!(found, ["Idle", "Busy"], "{found:?}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0184
///
/// ADR-0134: `value.` offers the fields of a struct binding and the
/// verbs whose `self` takes it, written as the call in the one form.
#[test]
fn completion_after_a_dot_on_a_struct_binding_offers_fields_and_the_call_form() {
    let source = "struct Counter { count: Int, }\nverb bump(ins self: Counter) -> Int { return 0; }\nverb main() -> Int {\n    erg counter: Counter = Counter { count: 1 };\n    counter.\n    return 0;\n}\n";
    let root = package("struct-members", &[("src/main.act", source)]);
    let path = root.join("src/main.act");
    let stdout = session(&[
        open(&path, source),
        request(2, "textDocument/completion", &path, &cursor_after(source, "counter.")),
    ]);
    let items = response_with_id(&stdout, 2)["result"].as_array().expect("items").clone();
    let field = items.iter().find(|item| item["label"] == "count").expect("field item");
    assert_eq!(field["kind"], 5, "{field}");
    let verb = items.iter().find(|item| item["label"] == "bump").expect("verb item");
    assert_eq!(verb["textEdit"]["newText"], "bump(self: ins counter, )", "{verb}");
    let _ = fs::remove_dir_all(root);
}

/// BUG-0184
///
/// While the text does not parse, a declaration of the program the
/// document last parsed to is found again in the current text, at the place
/// the current text has it.
#[test]
fn definition_survives_an_edit_that_does_not_parse() {
    let valid = "verb helper() -> Int { return 1; }\nverb main() -> Int { return helper(); }\n";
    let broken = "// a new first line\nverb helper() -> Int { return 1; }\nverb main() -> Int { return helper(); erg\n";
    let root = package("stale", &[("src/main.act", valid)]);
    let path = root.join("src/main.act");
    let position = position_after(broken, "return helper");
    let stdout = session(&[
        open(&path, valid),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":file_uri(&path),"version":2},"contentChanges":[{"text":broken}]}}),
        request(2, "textDocument/definition", &path, &position),
    ]);
    let result = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(result["range"]["start"], json!({"line":1,"character":5}), "{result}");
    let _ = fs::remove_dir_all(root);
}
