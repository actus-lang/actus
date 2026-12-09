//! `actus mcp` (ADR-0127): the Model Context Protocol server over standard
//! input and output. Each test starts the real binary, writes JSON-RPC
//! messages one per line, closes standard input and reads every response.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

const MANIFEST: &str =
    "[package]\nname = \"served\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const EMPTY_MAIN: &str = "verb main() {\n}\n";
/// `data` is moved by the call on line 5; `later` is declared on line 6.
const MOVE_MAIN: &str = "verb take(dat bytes: Buffer) {\n}\nverb main() -> Int {\n    erg data = Buffer[2];\n    take(bytes: dat data);\n    erg later: u32 = 1u32;\n    return 0;\n}\n";
const MISSING_ROLE: &str = "verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb main() {\n    erg a: Int = 2;\n    bump(value: a);\n}\n";
const WRONG_PARAMETER: &str = "verb scale(abs value: Int, abs factor: Int) -> Int {\n    return value * factor;\n}\n\nverb main() {\n    erg a: Int = 2;\n    erg b: Int = 3;\n    print(scale(value: abs a, factr: abs b));\n}\n";
const MOVED_BUFFER_ERROR: &str = "verb finish(dat data: Buffer) {\n    drop(data);\n}\n\nverb main() {\n    erg data: Buffer = Buffer[4];\n    finish(data: dat data);\n    print(buffer_length(buffer: abs data));\n}\n";
const SENTINEL_MARKER: &str = "SENTINEL_CONTENT_THAT_MUST_NEVER_BE_READ";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn temp_directory(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("actus-mcp-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("create the test directory");
    directory
}

fn write_file(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    fs::write(path, content).expect("write fixture file");
}

/// A core project: a manifest and `src/main.act`, plus `extra` files.
fn project(name: &str, main: &str, extra: &[(&str, &str)]) -> PathBuf {
    let root = temp_directory(name);
    write_file(&root, "Actus.toml", MANIFEST);
    write_file(&root, "src/main.act", main);
    for (path, content) in extra {
        write_file(&root, path, content);
    }
    root
}

/// A std project made by `actus new`, so that it has an `Actus.lock`.
fn std_project(name: &str, main: &str) -> PathBuf {
    let parent = temp_directory(name);
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["new", "served", "--runtime", "std", "--no-git"])
        .current_dir(&parent)
        .output()
        .expect("run actus new");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let root = parent.join("served");
    write_file(&root, "src/main.act", main);
    root
}

fn request(id: u64, method: &str, params: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn initialize(id: u64, version: &str) -> Value {
    request(
        id,
        "initialize",
        &json!({
            "protocolVersion": version,
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" },
        }),
    )
}

fn notification(method: &str) -> Value {
    json!({ "jsonrpc": "2.0", "method": method })
}

fn call_request(id: u64, tool: &str, arguments: &Value) -> Value {
    request(id, "tools/call", &json!({ "name": tool, "arguments": arguments }))
}

/// Writes `lines` to `actus mcp` started in `root`, closes its standard
/// input and returns its responses. Every line of standard output must be a
/// JSON-RPC 2.0 message, standard error must stay empty and the exit status
/// must be 0.
fn run_lines(root: &Path, lines: &[String]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("mcp")
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start actus mcp");
    let mut input = child.stdin.take().expect("standard input");
    for line in lines {
        writeln!(input, "{line}").expect("write a message");
    }
    drop(input);
    let output = child.wait_with_output().expect("wait for actus mcp");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "", "standard error must stay empty");
    assert_eq!(output.status.code(), Some(0));
    String::from_utf8(output.stdout)
        .expect("UTF-8 output")
        .lines()
        .map(|line| {
            let message: Value = serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("not JSON ({error}): {line}"));
            assert_eq!(message["jsonrpc"], "2.0", "not a JSON-RPC message: {line}");
            message
        })
        .collect()
}

fn run(root: &Path, messages: &[Value]) -> Vec<Value> {
    let lines: Vec<String> = messages.iter().map(Value::to_string).collect();
    run_lines(root, &lines)
}

/// Initializes a session, runs `messages` and returns their responses only.
fn run_initialized(root: &Path, messages: &[Value]) -> Vec<Value> {
    let mut all = vec![initialize(0, "2025-06-18"), notification("notifications/initialized")];
    all.extend_from_slice(messages);
    let mut responses = run(root, &all);
    responses.remove(0);
    responses
}

/// The `result` of one tool call.
fn call(root: &Path, tool: &str, arguments: &Value) -> Value {
    let mut responses = run_initialized(root, &[call_request(1, tool, arguments)]);
    assert_eq!(responses.len(), 1);
    let response = responses.remove(0);
    assert!(response.get("error").is_none(), "protocol error: {response}");
    response["result"].clone()
}

fn error_code(response: &Value) -> i64 {
    response["error"]["code"].as_i64().unwrap_or_else(|| panic!("not an error: {response}"))
}

fn text_of(result: &Value) -> &str {
    result["content"][0]["text"].as_str().expect("text content")
}

/// A path in a JSON string, compared by component and by canonical form so
/// that `/`, `\` and `/private/var` spellings are the same.
fn same_path(value: &Value, expected: &Path) -> bool {
    let given = Path::new(value.as_str().expect("a path string"));
    let canonical = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canonical(given) == canonical(expected)
}

fn diagnostic_codes(document: &Value) -> Vec<&str> {
    document["diagnostics"]
        .as_array()
        .expect("diagnostics")
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().expect("code"))
        .collect()
}

// --- protocol -------------------------------------------------------------

#[test]
fn initialize_echoes_each_supported_protocol_version() {
    let root = project("versions", EMPTY_MAIN, &[]);
    for version in ["2025-06-18", "2025-03-26", "2024-11-05"] {
        let responses = run(&root, &[initialize(1, version)]);
        assert_eq!(responses[0]["id"], 1);
        assert_eq!(responses[0]["result"]["protocolVersion"], version);
        assert_eq!(responses[0]["result"]["capabilities"]["tools"]["listChanged"], false);
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn initialize_with_an_unsupported_version_answers_the_newest() {
    let root = project("unsupported-version", EMPTY_MAIN, &[]);
    let responses = run(&root, &[initialize(1, "1999-01-01")]);
    assert_eq!(responses[0]["result"]["protocolVersion"], "2025-06-18");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn server_info_names_the_compiler_and_its_version() {
    let root = project("server-info", EMPTY_MAIN, &[]);
    let responses = run(&root, &[initialize(1, "2025-06-18")]);
    let info = &responses[0]["result"]["serverInfo"];
    assert_eq!(info["name"], "actus");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["version", "--format", "json"])
        .output()
        .expect("run actus version");
    let identity: Value = serde_json::from_slice(&output.stdout).expect("version JSON");
    assert_eq!(info["version"], identity["actus_version"]);
    let instructions = responses[0]["result"]["instructions"].as_str().expect("instructions");
    assert!(instructions.contains("read-only") && instructions.contains("Edition: alpha"));
    fs::remove_dir_all(&root).expect("remove the project");
}

/// REQ-CLI-0026, REQ-CLI-0030
#[test]
fn tools_list_has_seven_tools_with_schemas_and_only_package_add_writes() {
    let root = project("tools-list", EMPTY_MAIN, &[]);
    let responses = run_initialized(&root, &[request(1, "tools/list", &json!({}))]);
    let tools = responses[0]["result"]["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools.iter().map(|tool| tool["name"].as_str().expect("name")).collect();
    assert_eq!(
        names,
        [
            "check",
            "explain",
            "binding_state",
            "signature",
            "package_search",
            "package_info",
            "package_add"
        ]
    );
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{tool}");
        assert_eq!(tool["outputSchema"]["type"], "object", "{tool}");
        let annotations = &tool["annotations"];
        let reads_only = tool["name"] != "package_add";
        assert_eq!(annotations["readOnlyHint"], reads_only, "{tool}");
        assert_eq!(annotations["destructiveHint"], false, "{tool}");
        assert_eq!(annotations["idempotentHint"], reads_only, "{tool}");
        // The package tools read the catalog of the registry over the network.
        let reads_the_network =
            tool["name"].as_str().is_some_and(|name| name.starts_with("package_"));
        assert_eq!(annotations["openWorldHint"], reads_the_network, "{tool}");
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn ping_answers_an_empty_result_even_before_initialize() {
    let root = project("ping", EMPTY_MAIN, &[]);
    let responses = run(&root, &[request(7, "ping", &json!({}))]);
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["id"], 7);
    assert_eq!(responses[0]["result"], json!({}));
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn an_unknown_method_is_a_method_not_found_error() {
    let root = project("unknown-method", EMPTY_MAIN, &[]);
    let responses = run_initialized(&root, &[request(3, "resources/list", &json!({}))]);
    assert_eq!(responses[0]["id"], 3);
    assert_eq!(error_code(&responses[0]), -32601);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_request_before_initialize_is_rejected() {
    let root = project("before-initialize", EMPTY_MAIN, &[]);
    let responses = run(&root, &[request(1, "tools/list", &json!({}))]);
    assert_eq!(error_code(&responses[0]), -32600);
    assert_eq!(responses[0]["error"]["message"], "server not initialized");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn malformed_json_is_a_parse_error_with_a_null_id() {
    let root = project("parse-error", EMPTY_MAIN, &[]);
    let responses = run_lines(&root, &["{\"jsonrpc\": \"2.0\", \"id\": 1,".to_owned()]);
    assert_eq!(responses.len(), 1);
    assert_eq!(error_code(&responses[0]), -32700);
    assert_eq!(responses[0]["id"], Value::Null);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn the_session_goes_on_after_a_malformed_line() {
    let root = project("after-parse-error", EMPTY_MAIN, &[]);
    let lines = vec!["not json".to_owned(), request(2, "ping", &json!({})).to_string()];
    let responses = run_lines(&root, &lines);
    assert_eq!(error_code(&responses[0]), -32700);
    assert_eq!(responses[1]["id"], 2);
    assert_eq!(responses[1]["result"], json!({}));
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_batch_and_a_message_without_a_method_are_invalid_requests() {
    let root = project("invalid-request", EMPTY_MAIN, &[]);
    let lines = vec![
        json!([request(1, "ping", &json!({}))]).to_string(),
        json!({ "jsonrpc": "2.0", "id": 5 }).to_string(),
        json!({ "jsonrpc": "1.0", "id": 6, "method": "ping" }).to_string(),
    ];
    let responses = run_lines(&root, &lines);
    assert_eq!(responses.len(), 3);
    assert!(responses.iter().all(|response| error_code(response) == -32600), "{responses:?}");
    assert_eq!(responses[1]["id"], 5);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn a_notification_gets_no_response() {
    let root = project("notification", EMPTY_MAIN, &[]);
    let responses = run(
        &root,
        &[
            notification("notifications/initialized"),
            notification("notifications/cancelled"),
            notification("no/such/notification"),
        ],
    );
    assert!(responses.is_empty(), "{responses:?}");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn stdout_holds_only_json_rpc_lines_one_per_response() {
    let root = project("only-json", MISSING_ROLE, &[]);
    let mut messages = vec![
        request(1, "tools/list", &json!({})),
        call_request(2, "check", &json!({})),
        call_request(3, "explain", &json!({ "code": "E1016" })),
        call_request(4, "binding_state", &json!({ "path": "src/main.act", "line": 1 })),
        call_request(5, "signature", &json!({ "name": "bump" })),
        call_request(6, "no_such_tool", &json!({})),
    ];
    messages.push(notification("notifications/initialized"));
    let responses = run_initialized(&root, &messages);
    assert_eq!(responses.len(), 6, "one response per request, none for the notification");
    let ids: Vec<i64> = responses.iter().map(|r| r["id"].as_i64().expect("id")).collect();
    assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn an_unknown_tool_and_arguments_that_break_the_schema_are_invalid_params() {
    let root = project("invalid-params", EMPTY_MAIN, &[]);
    let responses = run_initialized(
        &root,
        &[
            call_request(1, "no_such_tool", &json!({})),
            call_request(2, "explain", &json!({})),
            call_request(3, "explain", &json!({ "code": 1005 })),
            call_request(4, "check", &json!({ "unknown": true })),
            call_request(5, "binding_state", &json!({ "path": "src/main.act", "line": 0 })),
            call_request(6, "check", &json!({ "files": [{ "path": "src/main.act" }] })),
            request(7, "tools/call", &json!({})),
        ],
    );
    assert_eq!(responses.len(), 7);
    for response in &responses {
        assert_eq!(error_code(response), -32602, "{response}");
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

// --- check ----------------------------------------------------------------

#[test]
fn check_reports_the_diagnostics_and_fixes_of_a_program_with_errors() {
    let root = project("check-errors", MISSING_ROLE, &[]);
    let result = call(&root, "check", &json!({}));
    assert_eq!(result["isError"], false, "a program with errors is still a result");
    let document = &result["structuredContent"];
    assert_eq!(document["command"], "check");
    assert_eq!(document["success"], false);
    assert_eq!(diagnostic_codes(document), ["E1016"]);
    let fix = &document["diagnostics"][0]["fixes"][0];
    assert_eq!(fix["applicability"], "review");
    assert_eq!(fix["title"], "use `ins`");
    let text: Value = serde_json::from_str(text_of(&result)).expect("the text is the document");
    assert_eq!(&text, document);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_reports_a_safe_fix_with_its_applicability() {
    let root = project("check-safe-fix", WRONG_PARAMETER, &[]);
    let document = call(&root, "check", &json!({}))["structuredContent"].clone();
    assert_eq!(diagnostic_codes(&document), ["E1012"]);
    let fix = &document["diagnostics"][0]["fixes"][0];
    assert_eq!(fix["applicability"], "safe");
    assert_eq!(fix["title"], "rename to `factor`");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_reports_a_moved_binding() {
    let root = project("check-moved", MOVED_BUFFER_ERROR, &[]);
    let document = call(&root, "check", &json!({}))["structuredContent"].clone();
    assert_eq!(diagnostic_codes(&document), ["E1005"]);
    assert!(same_path(&document["diagnostics"][0]["source_path"], &root.join("src/main.act")));
    assert_eq!(document["diagnostics"][0]["start"]["line"], 8);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_of_a_valid_project_succeeds() {
    let root = project("check-valid", EMPTY_MAIN, &[]);
    let document = call(&root, "check", &json!({}))["structuredContent"].clone();
    assert_eq!(document["success"], true);
    assert_eq!(document["diagnostics"], json!([]));
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_takes_a_project_directory_or_a_file() {
    let root = project("check-path", EMPTY_MAIN, &[]);
    for path in ["src/main.act", ".", "./src/../src/main.act"] {
        let document = call(&root, "check", &json!({ "path": path }))["structuredContent"].clone();
        assert_eq!(document["success"], true, "{path}: {document}");
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_uses_the_text_of_an_unsaved_file_instead_of_the_file_on_disk() {
    let root = project("check-overlay", MISSING_ROLE, &[]);
    let arguments = json!({ "files": [{ "path": "src/main.act", "text": EMPTY_MAIN }] });
    let document = call(&root, "check", &arguments)["structuredContent"].clone();
    assert_eq!(document["success"], true, "{document}");
    assert_eq!(fs::read_to_string(root.join("src/main.act")).expect("main"), MISSING_ROLE);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_finds_an_error_in_an_unsaved_file_that_disk_does_not_have() {
    let root = project("check-overlay-error", EMPTY_MAIN, &[]);
    let arguments = json!({ "files": [{ "path": "src/main.act", "text": MISSING_ROLE }] });
    let document = call(&root, "check", &arguments)["structuredContent"].clone();
    assert_eq!(diagnostic_codes(&document), ["E1016"]);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_strict_adds_the_strict_conformance_checks() {
    let root = project("check-strict", EMPTY_MAIN, &[]);
    let standard = call(&root, "check", &json!({}))["structuredContent"].clone();
    assert_eq!(standard["strict"], false);
    assert_eq!(standard["success"], true);
    let strict = call(&root, "check", &json!({ "strict": true }))["structuredContent"].clone();
    assert_eq!(strict["strict"], true);
    assert_eq!(strict["success"], false);
    assert!(diagnostic_codes(&strict).contains(&"E1840"), "{strict}");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn check_reports_a_missing_lockfile_and_does_not_create_it() {
    let root = std_project("check-no-lock", EMPTY_MAIN);
    fs::remove_file(root.join("Actus.lock")).expect("remove the lockfile");
    let result = call(&root, "check", &json!({}));
    assert_eq!(result["isError"], false);
    assert_eq!(diagnostic_codes(&result["structuredContent"]), ["E1800"]);
    assert!(!root.join("Actus.lock").exists(), "the server must not write Actus.lock");
    fs::remove_dir_all(root.parent().expect("parent")).expect("remove the project");
}

// --- explain --------------------------------------------------------------

#[test]
fn explain_returns_the_catalog_entry_of_a_code() {
    let root = project("explain", EMPTY_MAIN, &[]);
    let result = call(&root, "explain", &json!({ "code": "E1005" }));
    assert_eq!(result["isError"], false);
    let entry = &result["structuredContent"];
    assert_eq!(entry["code"], "E1005");
    assert_eq!(entry["title"], "use of a moved binding");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["explain", "E1005", "--format", "json"])
        .output()
        .expect("run actus explain");
    let cli: Value = serde_json::from_slice(&output.stdout).expect("explain JSON");
    assert_eq!(entry["markdown"], cli["markdown"], "the same entry as `actus explain`");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn explain_rejects_unknown_and_malformed_codes_with_the_message_of_actus_explain() {
    let root = project("explain-errors", EMPTY_MAIN, &[]);
    for code in ["E9999", "e1005", "1005", "E10050"] {
        let result = call(&root, "explain", &json!({ "code": code }));
        assert_eq!(result["isError"], true, "{code}");
        let cli = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["explain", code])
            .output()
            .expect("run actus explain");
        let expected = String::from_utf8_lossy(&cli.stderr).replace("error: ", "");
        assert_eq!(text_of(&result), expected.trim_end(), "{code}");
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

// --- binding_state --------------------------------------------------------

fn binding<'a>(result: &'a Value, name: &str) -> &'a Value {
    result["structuredContent"]["bindings"]
        .as_array()
        .expect("bindings")
        .iter()
        .find(|binding| binding["name"] == name)
        .unwrap_or_else(|| panic!("no binding `{name}` in {result}"))
}

#[test]
fn binding_state_is_the_state_at_the_line_asked_about() {
    let root = project("binding-state", MOVE_MAIN, &[]);
    let at =
        |line: u64| call(&root, "binding_state", &json!({ "path": "src/main.act", "line": line }));
    let before = at(4);
    assert_eq!(before["isError"], false, "{before}");
    let data = binding(&before, "data");
    assert_eq!((data["role"].as_str(), data["type"].as_str()), (Some("erg"), Some("Buffer")));
    assert_eq!(data["ownership"], "active");
    assert_eq!(data["access"], "mutable");
    assert_eq!(data["changed_by"], Value::Null);
    assert_eq!(data["declared_at"], json!({ "line": 4, "column": 5 }));
    assert_eq!(before["structuredContent"]["line"], 4);
    assert!(same_path(&before["structuredContent"]["file"], &root.join("src/main.act")));

    let after = at(5);
    let moved = binding(&after, "data");
    assert_eq!(moved["ownership"], "moved");
    assert_eq!(
        moved["changed_by"],
        json!({
            "kind": "moved",
            "cause": { "kind": "dat_argument", "callee": "take", "parameter": "bytes" },
            "line": 5,
            "column": 21,
        })
    );
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_with_a_column_leaves_out_what_is_declared_later_on_the_line() {
    let root = project("binding-column", MOVE_MAIN, &[]);
    let at = |column: u64| {
        let arguments = json!({ "path": "src/main.act", "line": 6, "column": column });
        call(&root, "binding_state", &arguments)
    };
    let names = |result: &Value| -> Vec<String> {
        result["structuredContent"]["bindings"]
            .as_array()
            .expect("bindings")
            .iter()
            .map(|binding| binding["name"].as_str().expect("name").to_owned())
            .collect()
    };
    assert_eq!(names(&at(1)), ["data"]);
    assert_eq!(names(&at(5)), ["data", "later"]);
    assert_eq!(at(5)["structuredContent"]["column"], 5);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_of_a_parameter_names_its_role() {
    let root = project("binding-parameter", MOVE_MAIN, &[]);
    let result = call(&root, "binding_state", &json!({ "path": "src/main.act", "line": 1 }));
    let bytes = binding(&result, "bytes");
    assert_eq!(bytes["role"], "dat");
    assert_eq!(bytes["ownership"], "active");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_sees_an_unsaved_file() {
    let root = project("binding-overlay", EMPTY_MAIN, &[]);
    let arguments = json!({
        "path": "src/main.act",
        "line": 5,
        "files": [{ "path": "src/main.act", "text": MOVE_MAIN }],
    });
    let result = call(&root, "binding_state", &arguments);
    assert_eq!(binding(&result, "data")["ownership"], "moved", "{result}");
    assert_eq!(fs::read_to_string(root.join("src/main.act")).expect("main"), EMPTY_MAIN);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_of_a_module_file_uses_the_project_that_governs_it() {
    let facade = "open scale;\n";
    let scale = "\"\"\"Doubles a number.\"\"\"\nopen verb double(abs value: Int) -> Int {\n    erg result: Int = value * 2;\n    return result;\n}\n";
    let main = "import geometry;\n\nverb main() {\n}\n";
    let root = project(
        "binding-module",
        main,
        &[("src/geometry/geometry.act", facade), ("src/geometry/scale.act", scale)],
    );
    let arguments = json!({ "path": "src/geometry/scale.act", "line": 3 });
    let result = call(&root, "binding_state", &arguments);
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(binding(&result, "value")["role"], "abs");
    assert_eq!(binding(&result, "result")["type"], "Int");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_of_a_module_file_analyzes_the_whole_project() {
    // A sibling of the file imports a child module of its own module. Checking
    // the module file on its own loads that module twice (E1110), so the tool
    // analyzes the project from its entry file.
    let main = "import shapes;\n\nverb main() {\n}\n";
    let root = project(
        "binding-whole-project",
        main,
        &[
            ("src/shapes/shapes.act", "open area;\nopen use_extra;\nopen extra;\n"),
            (
                "src/shapes/area.act",
                "open verb area(abs side: Int) -> Int {\n    erg doubled: Int = side * 2;\n    return doubled;\n}\n",
            ),
            (
                "src/shapes/use_extra.act",
                "import {\n    shapes::extra,\n};\n\nverb helper() -> Int {\n    return extra::one();\n}\n",
            ),
            ("src/shapes/extra/extra.act", "open one;\n"),
            ("src/shapes/extra/one.act", "open verb one() -> Int {\n    return 1;\n}\n"),
        ],
    );
    let arguments = json!({ "path": "src/shapes/area.act", "line": 2 });
    let result = call(&root, "binding_state", &arguments);
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(binding(&result, "side")["role"], "abs");
    assert_eq!(binding(&result, "doubled")["type"], "Int");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_outside_the_text_of_the_file_is_an_error_result() {
    let root = project("binding-range", MOVE_MAIN, &[]);
    for arguments in [
        json!({ "path": "src/main.act", "line": 99 }),
        json!({ "path": "src/main.act", "line": 6, "column": 400 }),
    ] {
        let result = call(&root, "binding_state", &arguments);
        assert_eq!(result["isError"], true, "{arguments}");
        assert!(text_of(&result).contains("is outside"), "{}", text_of(&result));
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_of_a_file_the_project_does_not_reach_is_an_error_result() {
    let root = project("binding-unreached", MOVE_MAIN, &[("src/unused.act", EMPTY_MAIN)]);
    let arguments = json!({ "path": "src/unused.act", "line": 1, "path_root": "src/main.act" });
    let result = call(&root, "binding_state", &arguments);
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        text_of(&result).contains("is not part of the analyzed project"),
        "{}",
        text_of(&result)
    );
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_of_a_file_that_does_not_exist_is_an_error_result() {
    let root = project("binding-missing", MOVE_MAIN, &[]);
    let result = call(&root, "binding_state", &json!({ "path": "src/nothing.act", "line": 1 }));
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("does not exist"), "{}", text_of(&result));
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn binding_state_of_a_project_that_does_not_check_returns_its_diagnostics() {
    let root = project("binding-broken", MOVED_BUFFER_ERROR, &[]);
    let result = call(&root, "binding_state", &json!({ "path": "src/main.act", "line": 6 }));
    assert_eq!(result["isError"], true);
    assert_eq!(diagnostic_codes(&result["structuredContent"]), ["E1005"]);
    assert!(text_of(&result).contains("does not check"), "{}", text_of(&result));
    fs::remove_dir_all(&root).expect("remove the project");
}

// --- signature ------------------------------------------------------------

const GEOMETRY_FACADE: &str = "open area;\n";
const GEOMETRY_AREA: &str = "\"\"\"Area of a square.\n\nThe `abs` side is only read.\"\"\"\nopen verb area(abs side: Int) -> Int {\n    return side * side;\n}\n";
const GEOMETRY_MAIN: &str = "import geometry;\n\nverb main() {\n}\n";

fn geometry_project(name: &str) -> PathBuf {
    project(
        name,
        GEOMETRY_MAIN,
        &[("src/geometry/geometry.act", GEOMETRY_FACADE), ("src/geometry/area.act", GEOMETRY_AREA)],
    )
}

fn matches_of(result: &Value) -> &Vec<Value> {
    result["structuredContent"]["matches"].as_array().expect("matches")
}

#[test]
fn signature_of_a_project_verb_has_roles_types_documentation_and_place() {
    let root = geometry_project("signature-project");
    for name in ["area", "geometry::area"] {
        let result = call(&root, "signature", &json!({ "name": name }));
        assert_eq!(result["isError"], false, "{name}: {result}");
        let found = matches_of(&result);
        assert_eq!(found.len(), 1, "{name}");
        let verb = &found[0];
        assert_eq!(
            (verb["name"].as_str(), verb["module"].as_str()),
            (Some("area"), Some("geometry"))
        );
        assert_eq!(verb["visibility"], "open");
        assert_eq!(verb["parameters"], json!([{ "name": "side", "role": "abs", "type": "Int" }]));
        assert_eq!(verb["returns"], "Int");
        assert!(verb["documentation"].as_str().expect("docs").starts_with("Area of a square."));
        assert!(same_path(&verb["source_path"], &root.join("src/geometry/area.act")));
        assert_eq!((verb["line"].as_u64(), verb["column"].as_u64()), (Some(4), Some(6)));
    }
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn signature_of_a_private_verb_is_private_and_returns_nothing() {
    let root = project("signature-private", MOVE_MAIN, &[]);
    let result = call(&root, "signature", &json!({ "name": "take" }));
    let verb = &matches_of(&result)[0];
    assert_eq!(verb["visibility"], "private");
    assert_eq!(verb["parameters"][0], json!({ "name": "bytes", "role": "dat", "type": "Buffer" }));
    assert_eq!(verb["returns"], Value::Null);
    assert_eq!(verb["documentation"], Value::Null);
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn signature_of_a_standard_library_verb() {
    let main = "import std::io;\n\nverb main() {\n}\n";
    let root = std_project("signature-std", main);
    let result = call(&root, "signature", &json!({ "name": "std::io::read_line" }));
    assert_eq!(result["isError"], false, "{result}");
    let verb = &matches_of(&result)[0];
    assert_eq!((verb["package"].as_str(), verb["module"].as_str()), (Some("std"), Some("std::io")));
    assert_eq!(verb["parameters"], json!([{ "name": "buffer", "role": "ins", "type": "Buffer" }]));
    assert_eq!(verb["returns"], "Result[Int, IoError]");
    assert!(verb["documentation"].as_str().expect("docs").contains("exact number of bytes"));
    assert_eq!(verb["visibility"], "open");
    fs::remove_dir_all(root.parent().expect("parent")).expect("remove the project");
}

#[test]
fn signature_of_a_target_specific_verb_finds_the_declaration_of_this_target_once() {
    let main = "import std::fs;\n\nverb main() {\n}\n";
    let root = std_project("signature-target", main);
    let result = call(&root, "signature", &json!({ "name": "std::fs::publish_file_coordinated" }));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(matches_of(&result).len(), 1, "{result}");
    assert_eq!(matches_of(&result)[0]["parameters"].as_array().expect("parameters").len(), 4);
    fs::remove_dir_all(root.parent().expect("parent")).expect("remove the project");
}

#[test]
fn signature_of_an_unknown_verb_is_an_error_result() {
    let root = geometry_project("signature-unknown");
    let result = call(&root, "signature", &json!({ "name": "perimeter" }));
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("no verb named `perimeter`"), "{}", text_of(&result));
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn signature_matches_whole_segments_only() {
    let root = geometry_project("signature-segments");
    let result = call(&root, "signature", &json!({ "name": "ometry::area" }));
    assert_eq!(result["isError"], true, "{result}");
    fs::remove_dir_all(&root).expect("remove the project");
}

#[test]
fn signature_of_a_project_that_does_not_check_returns_its_diagnostics() {
    let root = project("signature-broken", MOVED_BUFFER_ERROR, &[]);
    let result = call(&root, "signature", &json!({ "name": "main" }));
    assert_eq!(result["isError"], true);
    assert_eq!(diagnostic_codes(&result["structuredContent"]), ["E1005"]);
    fs::remove_dir_all(&root).expect("remove the project");
}

// --- path confinement -----------------------------------------------------

/// A project directory `root/inside` next to a directory `root/outside` that
/// holds an unreadable file with a marker no answer may contain. The server
/// is started in `inside`.
fn confined_project(name: &str) -> (PathBuf, PathBuf) {
    let parent = temp_directory(name);
    let inside = parent.join("inside");
    let outside = parent.join("outside");
    write_file(&inside, "Actus.toml", MANIFEST);
    write_file(&inside, "src/main.act", MOVE_MAIN);
    write_file(&outside, "secret.act", &format!("# {SENTINEL_MARKER}\nverb main() {{\n}}\n"));
    write_file(&outside, "Actus.toml", MANIFEST);
    make_unreadable(&outside.join("secret.act"));
    (inside, outside)
}

#[cfg(unix)]
fn make_unreadable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).expect("remove permissions");
}

#[cfg(not(unix))]
fn make_unreadable(_: &Path) {}

fn restore_readable(parent: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(
            parent.join("outside/secret.act"),
            fs::Permissions::from_mode(0o644),
        );
    }
    let _ = fs::remove_dir_all(parent);
}

/// Asserts that `result` refuses the path: an error result that names the
/// path and the root, and shows nothing of the file outside.
fn assert_refused(result: &Value, path: &str, inside: &Path) {
    assert_eq!(result["isError"], true, "{result}");
    let text = text_of(result);
    assert!(text.contains(&format!("`{path}`")), "the path is named: {text}");
    assert!(text.contains("outside the server root"), "{text}");
    let root = fs::canonicalize(inside).expect("canonical root");
    assert!(text.contains(&root.display().to_string()), "the root is named: {text}");
    assert!(!result.to_string().contains(SENTINEL_MARKER), "the file outside was read: {result}");
    assert!(result.get("structuredContent").is_none(), "nothing was analyzed: {result}");
}

#[test]
fn a_parent_directory_path_outside_the_root_is_refused_by_every_tool() {
    let (inside, outside) = confined_project("confine-parent");
    let path = "../outside/secret.act";
    for (tool, arguments) in [
        ("check", json!({ "path": path })),
        ("binding_state", json!({ "path": path, "line": 1 })),
        ("signature", json!({ "name": "main", "path": path })),
    ] {
        assert_refused(&call(&inside, tool, &arguments), path, &inside);
    }
    let directory = "../outside";
    assert_refused(&call(&inside, "check", &json!({ "path": directory })), directory, &inside);
    restore_readable(outside.parent().expect("parent"));
}

#[test]
fn an_absolute_path_outside_the_root_is_refused() {
    let (inside, outside) = confined_project("confine-absolute");
    let path = outside.join("secret.act").display().to_string();
    let result = call(&inside, "check", &json!({ "path": path }));
    assert_refused(&result, &path, &inside);
    let result = call(&inside, "binding_state", &json!({ "path": path, "line": 1 }));
    assert_refused(&result, &path, &inside);
    restore_readable(outside.parent().expect("parent"));
}

#[test]
fn a_path_outside_the_root_that_does_not_exist_is_refused_as_outside() {
    let (inside, outside) = confined_project("confine-missing");
    let path = "../outside/nothing.act";
    assert_refused(&call(&inside, "check", &json!({ "path": path })), path, &inside);
    restore_readable(outside.parent().expect("parent"));
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_inside_the_root_that_leads_outside_is_refused() {
    let (inside, outside) = confined_project("confine-symlink");
    std::os::unix::fs::symlink(outside.join("secret.act"), inside.join("src/link.act"))
        .expect("create the link");
    std::os::unix::fs::symlink(&outside, inside.join("linked")).expect("create the directory link");
    for path in ["src/link.act", "linked/secret.act", "linked"] {
        let result = call(&inside, "check", &json!({ "path": path }));
        assert_refused(&result, path, &inside);
        let result = call(&inside, "binding_state", &json!({ "path": path, "line": 1 }));
        assert_refused(&result, path, &inside);
    }
    restore_readable(outside.parent().expect("parent"));
}

#[test]
fn an_unsaved_file_outside_the_root_is_refused() {
    let (inside, outside) = confined_project("confine-overlay");
    for path in ["../outside/secret.act", "../outside/new.act"] {
        let arguments = json!({ "files": [{ "path": path, "text": EMPTY_MAIN }] });
        assert_refused(&call(&inside, "check", &arguments), path, &inside);
        let arguments =
            json!({ "path": "src/main.act", "line": 1, "files": [{ "path": path, "text": "x" }] });
        assert_refused(&call(&inside, "binding_state", &arguments), path, &inside);
        let arguments = json!({ "name": "take", "files": [{ "path": path, "text": "x" }] });
        assert_refused(&call(&inside, "signature", &arguments), path, &inside);
    }
    let absolute = outside.join("new.act").display().to_string();
    let arguments = json!({ "files": [{ "path": absolute, "text": EMPTY_MAIN }] });
    assert_refused(&call(&inside, "check", &arguments), &absolute, &inside);
    assert!(!outside.join("new.act").exists());
    restore_readable(outside.parent().expect("parent"));
}

#[cfg(unix)]
#[test]
fn an_unsaved_file_behind_a_link_that_leads_outside_is_refused() {
    let (inside, outside) = confined_project("confine-overlay-link");
    std::os::unix::fs::symlink(&outside, inside.join("linked")).expect("create the link");
    let path = "linked/new.act";
    let arguments = json!({ "files": [{ "path": path, "text": EMPTY_MAIN }] });
    assert_refused(&call(&inside, "check", &arguments), path, &inside);
    assert!(!outside.join("new.act").exists());
    restore_readable(outside.parent().expect("parent"));
}

#[test]
fn a_path_root_outside_the_root_is_refused() {
    let (inside, outside) = confined_project("confine-path-root");
    let arguments = json!({ "path": "src/main.act", "line": 1, "path_root": "../outside" });
    assert_refused(&call(&inside, "binding_state", &arguments), "../outside", &inside);
    restore_readable(outside.parent().expect("parent"));
}

#[test]
fn paths_inside_the_root_are_not_refused() {
    let (inside, outside) = confined_project("confine-inside");
    let absolute = inside.join("src/main.act").display().to_string();
    for path in ["src/main.act", "./src/main.act", "src/../src/main.act", absolute.as_str()] {
        let result = call(&inside, "check", &json!({ "path": path }));
        assert_eq!(result["isError"], false, "{path}: {result}");
        assert_eq!(result["structuredContent"]["success"], true, "{path}");
    }
    restore_readable(outside.parent().expect("parent"));
}

// --- read-only ------------------------------------------------------------

/// Every file below `root` with its bytes.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(directory: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(directory).expect("read the directory") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                files.insert(path.clone(), Vec::new());
                walk(&path, files);
            } else {
                files.insert(path.clone(), fs::read(&path).expect("read the file"));
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(root, &mut files);
    files
}

#[test]
fn no_tool_changes_the_project_directory() {
    let main = "import std::io;\n\nverb main() {\n}\n";
    let root = std_project("read-only", main);
    let calls = [
        call_request(1, "check", &json!({})),
        call_request(2, "check", &json!({ "strict": true })),
        call_request(
            3,
            "check",
            &json!({ "files": [{ "path": "src/main.act", "text": MISSING_ROLE },
                               { "path": "src/new.act", "text": EMPTY_MAIN }] }),
        ),
        call_request(4, "explain", &json!({ "code": "E1005" })),
        call_request(5, "binding_state", &json!({ "path": "src/main.act", "line": 3 })),
        call_request(6, "signature", &json!({ "name": "std::io::read_line" })),
        call_request(7, "check", &json!({ "path": "../elsewhere" })),
    ];
    let before = snapshot(&root);
    for single in &calls {
        let responses = run_initialized(&root, std::slice::from_ref(single));
        assert_eq!(responses.len(), 1);
        assert_eq!(snapshot(&root), before, "{single} changed the project");
    }
    let responses = run_initialized(&root, &calls);
    assert_eq!(responses.len(), calls.len());
    assert_eq!(snapshot(&root), before, "the session changed the project");
    fs::remove_dir_all(root.parent().expect("parent")).expect("remove the project");
}

#[test]
fn a_std_project_without_a_lockfile_gets_none_from_any_tool() {
    let main = "import std::io;\n\nverb main() {\n}\n";
    let root = std_project("read-only-no-lock", main);
    fs::remove_file(root.join("Actus.lock")).expect("remove the lockfile");
    let before = snapshot(&root);
    let responses = run_initialized(
        &root,
        &[
            call_request(1, "check", &json!({})),
            call_request(2, "binding_state", &json!({ "path": "src/main.act", "line": 3 })),
            call_request(3, "signature", &json!({ "name": "main" })),
        ],
    );
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[1]["result"]["isError"], true);
    assert_eq!(responses[2]["result"]["isError"], true);
    assert!(!root.join("Actus.lock").exists());
    assert_eq!(snapshot(&root), before);
    fs::remove_dir_all(root.parent().expect("parent")).expect("remove the project");
}

#[test]
fn the_command_takes_no_arguments() {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["mcp", "--port", "1"])
        .output()
        .expect("run actus mcp");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("error: "));
    let help =
        Command::new(env!("CARGO_BIN_EXE_actus")).args(["mcp", "--help"]).output().expect("help");
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).starts_with("usage: actus mcp"));
}
