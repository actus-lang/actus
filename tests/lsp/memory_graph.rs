use serde_json::{Value, json};

use crate::lsp_support::{response_with_id, run_lsp};

#[test]
fn memory_graph_exposes_compiler_owned_states_and_edges() {
    let uri = "file:///tmp/actus-lsp-memory-graph.act";
    let source = "\"\"\"Mutates a buffer.\"\"\"\nverb mutate(ins buffer: Buffer) { }\nverb slice(abs input: Buffer) -> abs Buffer { return input; }\nunsafe extern \"C\" verb host(erg code: Int) -> Int;\nverb main(abs ready: Bool) -> Int { erg buffer = Buffer[4]; erg code = 0; mutate(buffer: ins buffer); abs view = ref slice(input: abs buffer); return case abs ready { true if ready => host(code: erg code), _ => 1, }; }\n";
    let output = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"initializationOptions":{"actus":{"capabilities":["memoryGraph"]}}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":4,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"actus/memoryGraph","params":{"textDocument":{"uri":uri,"version":4}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let response = response_with_id(&output, 2);
    assert_eq!(response["result"]["state"], "available");
    assert_eq!(response["result"]["schemaVersion"], 1);
    assert!(response["result"]["complete"].as_bool().unwrap_or(false));
    assert!(has_kind(&response["result"]["nodes"], "binding"));
    assert!(has_kind(&response["result"]["nodes"], "view"));
    assert!(has_kind(&response["result"]["nodes"], "loan"));
    assert!(has_kind(&response["result"]["edges"], "viewOrigin"));
    assert!(has_kind(&response["result"]["edges"], "loan"));
}

#[test]
fn memory_graph_rejects_stale_document_versions_without_guessing() {
    let uri = "file:///tmp/actus-lsp-memory-graph-stale.act";
    let output = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":5,"text":"verb main() -> Int { return 0; }\n"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"actus/memoryGraph","params":{"textDocument":{"uri":uri,"version":4}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let response = response_with_id(&output, 2);
    assert!(response["result"].is_null());
    assert_eq!(response["actus"]["resultState"], "stale");
}

fn has_kind(values: &Value, kind: &str) -> bool {
    values.as_array().into_iter().flatten().any(|entry| entry["kind"] == kind)
}

/// A scalar is never released, so the cleanup nodes of the graph name no scalar binding: the
/// only binding released is the buffer, even though the verb also declares scalars.
///
/// REQ-CLEAN-0053, BUG-0182
#[test]
fn memory_graph_cleanup_actions_name_no_scalar_binding() {
    let uri = "file:///tmp/actus-lsp-memory-graph-scalar-cleanup.act";
    let source = "\"\"\"Declares scalars next to a buffer.\"\"\"\nverb work(erg n: Int) -> Int { erg count = 1; erg flag = true; erg wide: u64 = 7; erg buffer = Buffer[2]; return n + count; }\n";
    let output = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"initializationOptions":{"actus":{"capabilities":["memoryGraph"]}}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"actus/memoryGraph","params":{"textDocument":{"uri":uri,"version":1}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let response = response_with_id(&output, 2);
    assert_eq!(response["result"]["state"], "available", "{response}");
    let nodes = response["result"]["nodes"].as_array().expect("nodes");
    let name_of = |index: &Value| {
        let id = format!("binding:{index}");
        nodes.iter().find(|node| node["id"] == id.as_str()).map(|node| node["name"].clone())
    };
    let released = nodes
        .iter()
        .filter(|node| node["kind"] == "cleanup")
        .flat_map(|node| node["actions"].as_array().into_iter().flatten())
        .filter(|action| action["kind"] == "dropBinding")
        .map(|action| name_of(&action["bindingIndex"]).expect("a released binding is a node"))
        .collect::<Vec<_>>();
    assert!(!released.is_empty(), "the buffer is released: {nodes:?}");
    assert!(released.iter().all(|name| name == "buffer"), "released: {released:?}");
}
