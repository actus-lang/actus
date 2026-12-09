//! BUG-0259: the signature help of an intrinsic shows the labels and roles of
//! the table that the checker binds the call by, so a call written from the
//! signature is accepted.
use serde_json::{Value, json};

use crate::lsp_support::{position_after, response_with_id, run_lsp};

/// The labels of the signatures and of their parameters that the signature
/// help gives at `marker` in `source`.
fn signatures(source: &str, marker: &str) -> Vec<(String, Vec<String>)> {
    let uri = "file:///tmp/actus-lsp-intrinsic-signatures.act";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/signatureHelp","params":{"textDocument":{"uri":uri},"position":position_after(source, marker)}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let response = response_with_id(&run_lsp(messages.to_vec()), 2);
    let labels = |value: &Value| value["label"].as_str().unwrap_or_default().to_owned();
    response["result"]["signatures"]
        .as_array()
        .expect("signatures")
        .iter()
        .map(|signature| {
            let parameters = signature["parameters"].as_array().expect("parameters");
            (labels(signature), parameters.iter().map(labels).collect())
        })
        .collect()
}

/// BUG-0259
#[test]
fn append_shows_the_labels_and_roles_the_checker_binds() {
    let source = "verb main() -> Int { erg bytes: Buffer = Buffer[1]; erg added = append(handle: ins bytes, byte: 7); return added; }\n";
    assert_eq!(
        signatures(source, "append(handle"),
        vec![(
            "append(ins handle: Buffer, byte: u8) -> Int".to_owned(),
            vec!["ins handle: Buffer".to_owned(), "byte: u8".to_owned()]
        )]
    );
}

/// BUG-0259, REQ-COPY-0006
#[test]
fn copy_shows_its_abs_value() {
    let source = "verb main() -> Int { erg value: u32 = 4u32; erg again = copy(value: abs value); return again as Int; }\n";
    assert_eq!(
        signatures(source, "copy(value"),
        vec![(
            "copy(abs value: scalar) -> scalar".to_owned(),
            vec!["abs value: scalar".to_owned()]
        )]
    );
}

/// BUG-0259, REQ-STD-0003
#[test]
fn console_output_signatures_have_no_value() {
    let source = "verb main() -> Int { println(int: 3); return 0; }\n";
    let shown = signatures(source, "println(int");
    assert!(shown.iter().any(|(label, _)| label == "println(int: Int)"), "{shown:?}");
    assert!(
        shown.iter().any(|(label, _)| label == "println(format: String, bool: Bool)"),
        "{shown:?}"
    );
    assert!(shown.iter().all(|(label, _)| !label.contains("->")), "{shown:?}");
}
