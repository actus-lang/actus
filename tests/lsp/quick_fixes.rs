//! Quick fixes of the language server (ADR-0127): the fixes of
//! `actus check --format json` offered as `quickfix` code actions.

use serde_json::{Value, json};

use crate::lsp_support::run_lsp;

const SHUTDOWN: [&str; 2] = [
    r#"{"jsonrpc":"2.0","id":9,"method":"shutdown","params":null}"#,
    r#"{"jsonrpc":"2.0","method":"exit","params":null}"#,
];
const URI: &str = "file:///tmp/actus-lsp-quick-fix.act";
const WRONG_FIELD: &str = "struct Size {\n    width: Int,\n    height: Int,\n}\n\nverb main() {\n    erg size: Size = Size { width: 1, heigth: 2, };\n}\n";
const WILDCARD_FIRST: &str = "enum Color {\n    Red,\n    Green,\n}\n\nverb name(abs c: Color) -> Int {\n    return case c {\n        _ => 0,\n        Color.Red => 1,\n    };\n}\n\nverb main() {}\n";

fn open(version: i64, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":URI,"version":version,"text":text}}})
}

fn change(version: i64, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":URI,"version":version},"contentChanges":[{"text":text}]}})
}

fn code_action(id: i64, context: Value) -> Value {
    let whole = json!({"start":{"line":0,"character":0},"end":{"line":99,"character":0}});
    json!({"jsonrpc":"2.0","id":id,"method":"textDocument/codeAction","params":{"textDocument":{"uri":URI},"range":whole,"context":context}})
}

fn session(mut messages: Vec<Value>) -> Vec<Value> {
    messages.insert(0, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}));
    messages.extend(SHUTDOWN.iter().map(|line| serde_json::from_str::<Value>(line).unwrap()));
    let stdout = run_lsp(messages);
    stdout
        .split("Content-Length: ")
        .skip(1)
        .filter_map(|frame| frame.split_once("\r\n\r\n"))
        .filter_map(|(_, body)| serde_json::from_str::<Value>(body).ok())
        .collect()
}

fn response(messages: &[Value], id: i64) -> &Value {
    messages.iter().find(|message| message["id"] == id).expect("response with the id")
}

fn quick_fixes(messages: &[Value], id: i64) -> Vec<Value> {
    let actions = response(messages, id)["result"].as_array().expect("an action list");
    actions.iter().filter(|action| action["kind"] == "quickfix").cloned().collect()
}

fn published(messages: &[Value]) -> Vec<&Value> {
    messages.iter().filter(|m| m["method"] == "textDocument/publishDiagnostics").collect()
}

/// Applies the text edits of one document, from the last to the first, with
/// LSP positions counted in UTF-16 units.
fn apply(source: &str, edits: &Value) -> String {
    let offset = |position: &Value| {
        let (line, wanted) = (position["line"].as_u64().unwrap(), position["character"].as_u64());
        let start: usize = source.split_inclusive('\n').take(line as usize).map(str::len).sum();
        let mut units = 0;
        for (index, character) in source[start..].char_indices() {
            if units == wanted.unwrap() {
                return start + index;
            }
            units += character.len_utf16() as u64;
        }
        source.len()
    };
    let mut result = source.to_owned();
    for edit in edits.as_array().unwrap().iter().rev() {
        let (start, end) = (offset(&edit["range"]["start"]), offset(&edit["range"]["end"]));
        result.replace_range(start..end, edit["newText"].as_str().unwrap());
    }
    result
}

#[test]
fn quick_fix_renames_a_misspelled_field_and_clears_the_diagnostic() {
    let messages = session(vec![open(1, WRONG_FIELD), code_action(2, json!({"diagnostics":[]}))]);
    let fixes = quick_fixes(&messages, 2);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    let fix = &fixes[0];
    assert_eq!(fix["title"], "rename to `height`");
    assert_eq!(fix["isPreferred"], true);
    assert_eq!(fix["diagnostics"][0]["code"], "E1031");
    let edits = &fix["edit"]["changes"][URI];
    assert_eq!(
        edits,
        &json!([{"range":{"start":{"line":6,"character":38},"end":{"line":6,"character":44}},"newText":"height"}])
    );
    let fixed = apply(WRONG_FIELD, edits);
    assert!(fixed.contains("height: 2"), "{fixed}");
    let again = session(vec![open(1, WRONG_FIELD), change(2, &fixed)]);
    let last = published(&again).last().copied().expect("a publication").clone();
    assert_eq!(last["params"]["diagnostics"], json!([]), "{last}");
}

#[test]
fn quick_fix_for_a_review_fix_is_not_preferred() {
    let messages =
        session(vec![open(1, WILDCARD_FIRST), code_action(2, json!({"diagnostics":[]}))]);
    let fixes = quick_fixes(&messages, 2);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    assert_eq!(fixes[0]["title"], "remove the unreachable arm");
    assert_eq!(fixes[0]["diagnostics"][0]["code"], "E1046");
    assert_ne!(fixes[0]["isPreferred"], true, "{}", fixes[0]);
}

#[test]
fn quick_fix_range_counts_utf16_units_after_non_ascii_text() {
    let source = "struct Size {\n    width: Int,\n    height: Int,\n}\n\nverb main() {\n    erg size: Size = Size { width: 1, height: 2, };\n    print(\"é😀\"); print(size.heigth);\n}\n";
    let messages = session(vec![open(1, source), code_action(2, json!({"diagnostics":[]}))]);
    let fixes = quick_fixes(&messages, 2);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    // 4 spaces + `print("é😀");` (13 units, the emoji takes two) + 1 space +
    // `print(size.` (11) = 29 UTF-16 units, but 33 bytes before the field name.
    let range = &fixes[0]["edit"]["changes"][URI][0]["range"];
    assert_eq!(range["start"], json!({"line":7,"character":29}), "{range}");
    assert_eq!(range["end"], json!({"line":7,"character":35}), "{range}");
    assert!(apply(source, &fixes[0]["edit"]["changes"][URI]).contains("size.height"));
}

#[test]
fn quick_fix_uses_the_text_of_an_unsaved_change() {
    let fixed = WRONG_FIELD.replace("heigth", "height");
    let messages = session(vec![
        open(1, &fixed),
        change(2, WRONG_FIELD),
        code_action(3, json!({"diagnostics":[]})),
    ]);
    let fixes = quick_fixes(&messages, 3);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    assert_eq!(fixes[0]["edit"]["changes"][URI][0]["newText"], "height");
}

#[test]
fn quick_fix_is_not_offered_when_only_source_actions_are_requested() {
    let messages = session(vec![
        open(1, WRONG_FIELD),
        code_action(2, json!({"diagnostics":[],"only":["source.format"]})),
    ]);
    let actions = response(&messages, 2)["result"].as_array().unwrap();
    assert!(actions.iter().all(|action| action["kind"] != "quickfix"), "{actions:?}");
    assert!(actions.iter().any(|action| action["kind"] == "source.format"), "{actions:?}");
}

#[test]
fn quick_fix_is_offered_alone_when_only_quickfix_is_requested() {
    let messages = session(vec![
        open(1, WRONG_FIELD),
        code_action(2, json!({"diagnostics":[],"only":["quickfix"]})),
    ]);
    let actions = response(&messages, 2)["result"].as_array().unwrap();
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0]["kind"], "quickfix");
}

#[test]
fn quick_fix_is_not_offered_outside_the_requested_range() {
    let away = json!({"start":{"line":0,"character":0},"end":{"line":0,"character":3}});
    let mut request = code_action(2, json!({"diagnostics":[]}));
    request["params"]["range"] = away;
    let messages = session(vec![open(1, WRONG_FIELD), request]);
    assert!(quick_fixes(&messages, 2).is_empty());
}

#[test]
fn quick_fix_is_not_offered_for_a_diagnostic_without_a_fix() {
    let source = "verb main() -> Int { return \"wrong\"; }\n";
    let messages = session(vec![open(1, source), code_action(2, json!({"diagnostics":[]}))]);
    assert!(quick_fixes(&messages, 2).is_empty());
    assert!(
        response(&messages, 2)["result"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["kind"] != "quickfix")
    );
}

#[test]
fn quick_fix_inserts_a_missing_token_for_a_parse_error() {
    let source = "verb main() { erg answer = 1 }\n";
    let messages = session(vec![open(1, source), code_action(2, json!({"diagnostics":[]}))]);
    let fixes = quick_fixes(&messages, 2);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    assert_eq!(fixes[0]["isPreferred"], true);
    assert!(apply(source, &fixes[0]["edit"]["changes"][URI]).contains("answer = 1;"));
}

#[test]
fn quick_fix_follows_the_diagnostics_the_client_sent() {
    let other = json!({"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"code":"E1031","message":"x"});
    let messages =
        session(vec![open(1, WRONG_FIELD), code_action(2, json!({"diagnostics":[other]}))]);
    assert!(quick_fixes(&messages, 2).is_empty());
}

#[test]
fn quick_fix_is_offered_inside_a_package_project() {
    let root = crate::lsp_support::temp_root();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"fixed\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .unwrap();
    let path = root.join("src/main.act");
    std::fs::write(&path, WRONG_FIELD).unwrap();
    let uri = crate::lsp_support::file_uri(&path);
    let mut request = code_action(2, json!({"diagnostics":[]}));
    request["params"]["textDocument"]["uri"] = json!(uri);
    let mut opened = open(1, WRONG_FIELD);
    opened["params"]["textDocument"]["uri"] = json!(uri);
    let messages = session(vec![opened, request]);
    let fixes = quick_fixes(&messages, 2);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    assert_eq!(fixes[0]["edit"]["changes"][uri.as_str()][0]["newText"], "height");
    let _ = std::fs::remove_dir_all(&root);
}

/// REQ-VIEW-0090
#[test]
fn quick_fix_declares_an_ins_local_with_erg() {
    let source = "verb main() -> Int {\n    ins value: Int = 0;\n    return value;\n}\n";
    let messages = session(vec![open(1, source), code_action(2, json!({"diagnostics":[]}))]);
    let fixes = quick_fixes(&messages, 2);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    assert_eq!(fixes[0]["title"], "declare it with `erg`");
    assert_eq!(fixes[0]["isPreferred"], true);
    assert_eq!(fixes[0]["diagnostics"][0]["code"], "E1151");
    let edits = &fixes[0]["edit"]["changes"][URI];
    assert_eq!(
        edits,
        &json!([{"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":7}},"newText":"erg"}])
    );
    assert_eq!(apply(source, edits), source.replace("ins value", "erg value"));
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn quick_fix_writes_the_role_an_argument_left_out_and_is_preferred() {
    let source = "verb consume(dat packet: Buffer) {\n    drop(packet);\n}\n\nverb main() {\n    erg buffer: Buffer = Buffer[4];\n    consume(packet: buffer);\n}\n";
    let messages = session(vec![open(1, source), code_action(2, json!({"diagnostics":[]}))]);
    let fixes = quick_fixes(&messages, 2);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    assert_eq!(fixes[0]["title"], "use `dat`");
    assert_eq!(fixes[0]["isPreferred"], true);
    assert_eq!(fixes[0]["diagnostics"][0]["code"], "E1016");
    let edits = &fixes[0]["edit"]["changes"][URI];
    assert_eq!(
        edits,
        &json!([{"range":{"start":{"line":6,"character":20},"end":{"line":6,"character":20}},"newText":"dat "}])
    );
    assert_eq!(apply(source, edits), source.replace("packet: buffer", "packet: dat buffer"));
}
