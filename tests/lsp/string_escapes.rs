//! A document with string escapes keeps the positions of every later token (ADR-0137, bug #169):
//! a range is measured on the source, never on the decoded value.

use serde_json::{Value, json};

use crate::lsp_support::run_lsp;

/// The `textDocument/publishDiagnostics` notification of `uri` in the LSP output.
fn published(stdout: &str, uri: &str) -> Value {
    stdout
        .split("Content-Length: ")
        .skip(1)
        .filter_map(|frame| frame.split_once("\r\n\r\n"))
        .filter_map(|(_, body)| serde_json::from_str::<Value>(body).ok())
        .find(|message| {
            message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri
        })
        .expect("diagnostics for the document")
}

fn diagnostics_of(uri: &str, source: &str) -> Vec<Value> {
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    published(&stdout, uri)["params"]["diagnostics"].as_array().expect("diagnostics").clone()
}

/// REQ-LEX-0006, BUG-0169
#[test]
fn an_error_after_a_literal_with_escapes_is_at_its_source_position() {
    let source = "verb main() { println(string: \"a\\n\\\"b\\u{1F600}\\\\\"); @ }";
    let diagnostics = diagnostics_of("file:///tmp/actus-lsp-escapes-after.act", source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let at = source.find('@').expect("the stray character");
    assert_eq!(diagnostics[0]["code"], "E0001");
    assert_eq!(diagnostics[0]["range"]["start"], json!({"line":0,"character":at}));
    assert_eq!(diagnostics[0]["range"]["end"], json!({"line":0,"character":at + 1}));
}

/// REQ-LEX-0003, REQ-LEX-0006, BUG-0169
#[test]
fn an_invalid_escape_is_marked_over_the_escape_only() {
    let source = "verb main() {\n    println(string: \"x\\u{1F600}y\\qz\");\n}\n";
    let diagnostics = diagnostics_of("file:///tmp/actus-lsp-escapes-invalid.act", source);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let line_start = source.find("    println").expect("line");
    let at = source.find("\\q").expect("the escape") - line_start;
    assert_eq!(diagnostics[0]["code"], "E0028");
    assert_eq!(diagnostics[0]["range"]["start"], json!({"line":1,"character":at}));
    assert_eq!(diagnostics[0]["range"]["end"], json!({"line":1,"character":at + 2}));
}
