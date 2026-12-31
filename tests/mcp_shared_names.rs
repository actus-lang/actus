//! ADR-0141 step 3.8: `actus mcp` on a program whose two modules each declare
//! a struct, a role and a constant of one name. Full identity resolution in the
//! tools is step 5 (D10).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

const MANIFEST: &str =
    "[package]\nname = \"served\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

const MAIN: &str = "import left;\nimport right;\n\n\"\"\"Adds the sizes and limits of both modules.\"\"\"\nverb main() -> Int {\n    erg a: left::Header = left::make();\n    erg b: right::Header = right::make();\n    return a.length + b.width + left::LIMIT + right::LIMIT;\n}\n";

fn module_body(module: &str, field: &str, limit: u32) -> String {
    format!(
        "\"\"\"Header of the {module} module.\"\"\"\nopen struct Header {{\n    \"\"\"The size.\"\"\"\n    erg {field}: Int,\n}}\n\n\"\"\"Speaker of the {module} module.\"\"\"\nopen role Speaker {{\n    \"\"\"Speaks a number.\"\"\"\n    verb speak(abs self: Self) -> Int;\n}}\n\n\"\"\"Limit of the {module} module.\"\"\"\nopen const LIMIT: Int = {limit};\n\n\"\"\"Makes a header of the {module} module.\"\"\"\nopen verb make() -> Header {{\n    return Header {{ {field}: LIMIT }};\n}}\n"
    )
}

fn project() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-mcp-shared-{}-{}",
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
    write("src/main.act", MAIN);
    for (module, field, limit) in [("left", "length", 10), ("right", "width", 20)] {
        write(&format!("src/{module}/{module}.act"), "\"\"\"Facade.\"\"\"\nopen body;\n");
        write(&format!("src/{module}/body.act"), &module_body(module, field, limit));
    }
    root
}

/// The `result` of one tool call of `actus mcp` started in `root`.
fn call(root: &Path, tool: &str, arguments: &Value) -> Value {
    let messages = [
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":tool,"arguments":arguments}}),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("mcp")
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start actus mcp");
    let mut input = child.stdin.take().expect("standard input");
    for message in &messages {
        writeln!(input, "{message}").expect("write a message");
    }
    drop(input);
    let output = child.wait_with_output().expect("wait for actus mcp");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "", "standard error must stay empty");
    assert_eq!(output.status.code(), Some(0));
    let responses: Vec<Value> = String::from_utf8(output.stdout)
        .expect("UTF-8 output")
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON-RPC line"))
        .collect();
    let response = responses.iter().find(|message| message["id"] == 1).expect("the tool response");
    assert!(response.get("error").is_none(), "protocol error: {response}");
    response["result"].clone()
}

/// REQ-MOD-0011, REQ-MOD-0013, REQ-MOD-0014
///
/// The project checks, with no diagnostic for the names that two modules share.
#[test]
fn check_accepts_two_modules_that_declare_names_of_one_kind() {
    let root = project();
    let result = call(&root, "check", &json!({}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["diagnostics"], json!([]), "{result}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011
///
/// A verb of one name in two modules is two matches, each with the type its
/// own module declares.
#[test]
fn signature_lists_the_verb_of_each_module_with_its_own_type() {
    let root = project();
    let result = call(&root, "signature", &json!({ "name": "make" }));
    let matches = result["structuredContent"]["matches"].as_array().expect("matches");
    let found: Vec<(&str, &str)> = matches
        .iter()
        .map(|found| (found["module"].as_str().unwrap(), found["returns"].as_str().unwrap()))
        .collect();
    assert_eq!(found, [("left", "left::Header"), ("right", "right::Header")]);
    let result = call(&root, "signature", &json!({ "name": "right::make" }));
    let matches = result["structuredContent"]["matches"].as_array().expect("matches");
    assert_eq!(matches.len(), 1, "{result}");
    assert_eq!(matches[0]["returns"], "right::Header");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0011
///
/// A binding is shown with the type of the module that declares it.
#[test]
fn binding_state_names_the_type_of_each_module() {
    let root = project();
    let result = call(&root, "binding_state", &json!({ "path": "src/main.act", "line": 8 }));
    let bindings = result["structuredContent"]["bindings"].as_array().expect("bindings");
    let types: Vec<(&str, &str)> = bindings
        .iter()
        .map(|binding| (binding["name"].as_str().unwrap(), binding["type"].as_str().unwrap()))
        .collect();
    assert_eq!(types, [("a", "left::Header"), ("b", "right::Header")]);
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0036
///
/// The method of a role is a match beside the verb of its name, as its role declares it and as each
/// type performs it.
#[test]
fn signature_lists_the_method_of_a_role_with_its_performers() {
    let root = project();
    let append = |path: &str, text: &str| {
        let path = root.join(path);
        let source = fs::read_to_string(&path).expect("read the module");
        fs::write(path, source + text).expect("write the module");
    };
    let performance = "\nopen perform Speaker for Header {\n    verb speak(abs self: Header) -> Int { return self.length; }\n}\n";
    append("src/left/body.act", performance);
    append("src/right/body.act", "\nopen verb speak(abs count: Int) -> Int { return count; }\n");
    let found = |name: &str| {
        let result = call(&root, "signature", &json!({ "name": name }));
        let matches = result["structuredContent"]["matches"].as_array().expect("matches").clone();
        let part = |found: &Value, key: &str| found[key].as_str().unwrap_or("none").to_owned();
        let parts = ["module", "role", "performer"];
        matches.iter().map(|found| parts.map(|key| part(found, key))).collect::<Vec<_>>()
    };
    let in_left = [["left", "Speaker", "none"], ["left", "Speaker", "left::Header"]];
    let in_right = [["right", "Speaker", "none"], ["right", "none", "none"]];
    assert_eq!(found("speak"), [in_left, in_right].concat());
    assert_eq!(found("left::Speaker::speak"), in_left);
    assert_eq!(found("right::speak"), [in_right[1]]);
    let _ = fs::remove_dir_all(root);
}
