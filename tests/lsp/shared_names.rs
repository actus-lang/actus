//! ADR-0141 step 3.8: two types, roles or constants of one name in two modules.
//! Hover, definition and member completion answer with the declaration of the
//! module the file asked about names, and nothing panics. Full identity
//! resolution in the tools is step 5 (D10).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, position_after, response_with_id, run_lsp, temp_root};

const MANIFEST: &str =
    "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LOCKFILE: &str = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";

fn module_body(module: &str, field: &str, limit: u32) -> String {
    format!(
        "\"\"\"Header of the {module} module.\"\"\"\nopen struct Header {{\n    \"\"\"The size.\"\"\"\n    erg {field}: Int,\n}}\n\n\"\"\"Speaker of the {module} module.\"\"\"\nopen role Speaker {{\n    \"\"\"Speaks a number.\"\"\"\n    verb speak(abs self: Self) -> Int;\n}}\n\n\"\"\"Speaker performed by the header of the {module} module.\"\"\"\nopen perform Speaker for Header {{\n    \"\"\"Speaks the size.\"\"\"\n    verb speak(abs self: Header) -> Int {{ return self.{field}; }}\n}}\n\n\"\"\"Limit of the {module} module.\"\"\"\nopen const LIMIT: Int = {limit};\n\n\"\"\"Makes a header.\"\"\"\nopen verb make() -> Header {{\n    return Header {{ {field}: LIMIT }};\n}}\n"
    )
}

const MAIN: &str = "import left;\nimport right;\n\n\"\"\"Adds the sizes and limits of both modules.\"\"\"\nverb main() -> Int {\n    erg a: left::Header = left::make();\n    erg b: right::Header = right::make();\n    return a.length + b.width + left::LIMIT + right::LIMIT;\n}\n";

const MODULES: [(&str, &str, u32); 2] = [("left", "length", 10), ("right", "width", 20)];

fn project() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = temp_root().with_file_name(format!(
        "actus-lsp-shared-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    };
    write("Actus.toml", MANIFEST);
    write("Actus.lock", LOCKFILE);
    write("src/main.act", MAIN);
    for (module, field, limit) in MODULES {
        write(&format!("src/{module}/{module}.act"), "\"\"\"Facade.\"\"\"\nopen body;\n");
        write(&format!("src/{module}/body.act"), &module_body(module, field, limit));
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

/// Runs `messages` after the handshake and returns the whole output.
fn session(messages: &[Value]) -> String {
    let mut all = vec![json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})];
    all.extend(messages.iter().cloned());
    all.push(json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}));
    all.push(json!({"jsonrpc":"2.0","method":"exit","params":null}));
    run_lsp(all)
}

fn body_path(root: &Path, module: &str) -> PathBuf {
    root.join(format!("src/{module}/body.act"))
}

/// The line of the first line of `source` that starts with `prefix`.
fn line_of(source: &str, prefix: &str) -> usize {
    source.lines().position(|line| line.starts_with(prefix)).expect("a declaration line")
}

fn result_of(stdout: &str, id: i64) -> Value {
    let response = response_with_id(stdout, id);
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

/// REQ-MOD-0011, REQ-MOD-0013, REQ-MOD-0014
///
/// Go to Definition on a qualified type, constant or role of one name goes to
/// the module that qualifier names.
#[test]
fn definition_of_a_qualified_name_goes_to_the_module_it_names() {
    let root = project();
    let main = root.join("src/main.act");
    for (module, field, limit) in MODULES {
        let body = module_body(module, field, limit);
        for (marker, declaration) in [
            (format!("{module}::Header"), "open struct Header"),
            (format!("{module}::LIMIT"), "open const LIMIT"),
        ] {
            let stdout = session(&[
                open(&main, MAIN),
                request(2, "textDocument/definition", &main, &position_after(MAIN, &marker)),
            ]);
            let result = result_of(&stdout, 2);
            assert_eq!(result["uri"], file_uri(&body_path(&root, module)), "{marker}: {result}");
            assert_eq!(result["range"]["start"]["line"], line_of(&body, declaration), "{marker}");
        }
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011, REQ-MOD-0013, REQ-MOD-0014
///
/// Inside a module file, an unqualified type, role or constant is the
/// declaration of that module, though another module declares one of the name.
#[test]
fn definition_inside_a_module_file_finds_the_declaration_of_that_module() {
    let root = project();
    for (module, field, limit) in MODULES {
        let body = module_body(module, field, limit);
        let path = body_path(&root, module);
        for (marker, declaration) in [
            ("-> Header", "open struct Header"),
            ("perform Speaker", "open role Speaker"),
            (": LIMIT", "open const LIMIT"),
        ] {
            let stdout = session(&[
                open(&path, &body),
                request(2, "textDocument/definition", &path, &position_after(&body, marker)),
            ]);
            let result = result_of(&stdout, 2);
            assert_eq!(result["uri"], file_uri(&path), "{module} {marker}: {result}");
            assert_eq!(result["range"]["start"]["line"], line_of(&body, declaration), "{marker}");
        }
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011
///
/// Hover on a qualified type shows the documentation of the declaration of the
/// module it names.
#[test]
fn hover_on_a_qualified_type_shows_the_declaration_of_its_module() {
    let root = project();
    let main = root.join("src/main.act");
    for (module, other) in [("left", "right"), ("right", "left")] {
        let marker = format!("{module}::Header");
        let stdout = session(&[
            open(&main, MAIN),
            request(2, "textDocument/hover", &main, &position_after(MAIN, &marker)),
        ]);
        let text =
            result_of(&stdout, 2)["contents"]["value"].as_str().expect("hover text").to_owned();
        assert!(text.contains(&format!("Header of the {module} module")), "{text}");
        assert!(!text.contains(&format!("the {other} module")), "{text}");
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011
///
/// Member completion offers the fields of the struct the program declares
/// itself, though two modules that it imports declare a struct of the name.
#[test]
fn field_completion_offers_the_fields_of_the_programs_own_struct() {
    let root = project();
    let main = root.join("src/main.act");
    let source = "import left;\nimport right;\nstruct Header { size: Int, }\nverb main() -> Int {\n    erg header: Header = Header { size: 1 };\n    header.\n    return 0;\n}\n";
    let stdout = session(&[
        open(&main, source),
        request(2, "textDocument/completion", &main, &cursor_after(source, "header.")),
    ]);
    let items = result_of(&stdout, 2);
    let fields: Vec<&str> = items
        .as_array()
        .expect("items")
        .iter()
        .filter(|item| item["kind"] == 5)
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(fields, ["size"]);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011
///
/// Hover, definition and completion at every name of the three files are
/// answered without an error and without ending the server.
#[test]
fn no_request_fails_on_a_program_with_two_names_of_one_kind() {
    let root = project();
    let files = [
        (root.join("src/main.act"), MAIN.to_owned()),
        (body_path(&root, "left"), module_body("left", "length", 10)),
        (body_path(&root, "right"), module_body("right", "width", 20)),
    ];
    for (path, source) in &files {
        let mut messages = vec![open(path, source)];
        let mut id = 2;
        let bytes = source.as_bytes();
        let starts = (0..source.len()).filter(|offset| {
            let name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
            name(bytes[*offset]) && (*offset == 0 || !name(bytes[*offset - 1]))
        });
        for offset in starts {
            let line = source[..offset].bytes().filter(|byte| *byte == b'\n').count();
            let start = source[..offset].rfind('\n').map_or(0, |index| index + 1);
            let position = json!({"line":line,"character":offset - start});
            for method in
                ["textDocument/hover", "textDocument/definition", "textDocument/completion"]
            {
                messages.push(request(id, method, path, &position));
                id += 1;
            }
        }
        let stdout = session(&messages);
        for id in 2..id {
            let response = response_with_id(&stdout, id);
            assert!(response.get("error").is_none(), "{path:?} request {id}: {response}");
        }
    }
    let _ = fs::remove_dir_all(root);
}
