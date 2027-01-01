//! The ownership history in `actus/memoryGraph` (ADR-0128): `transitions`
//! carries one entry per recorded event, and a binding node says whether its
//! type is a scalar.

use serde_json::{Value, json};

use crate::lsp_support::{response_with_id, run_lsp};

const PRELUDE: &str = "verb take(dat bytes: Buffer) {\n}\nverb observe(abs bytes: Buffer) {\n}\nverb update(ins slot: Int) {\n    slot += 1;\n}\n";

fn graph(source: &str) -> Value {
    let uri = "file:///tmp/actus-lsp-memory-graph-history.act";
    let output = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"initializationOptions":{"actus":{"capabilities":["memoryGraph"]}}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"actus/memoryGraph","params":{"textDocument":{"uri":uri,"version":1}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let response = response_with_id(&output, 2);
    assert_eq!(response["result"]["state"], "available", "{response}");
    response["result"].clone()
}

fn node_id(graph: &Value, name: &str) -> String {
    graph["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|node| node["kind"] == "binding" && node["name"] == name)
        .unwrap_or_else(|| panic!("no binding `{name}` in {graph}"))["id"]
        .as_str()
        .expect("node id")
        .to_owned()
}

/// The history entries of one binding, in the order of the list.
fn events(graph: &Value, name: &str) -> Vec<Value> {
    let id = node_id(graph, name);
    graph["transitions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry["node"] == id.as_str() && entry["source"] == "ownership-history")
        .cloned()
        .collect()
}

fn kinds(events: &[Value]) -> Vec<&str> {
    events.iter().map(|event| event["kind"].as_str().expect("kind")).collect()
}

fn state(ownership: &str, access: &str) -> Value {
    json!({"ownership": ownership, "access": access})
}

/// REQ-OWN-0082
#[test]
fn a_dat_argument_is_a_moved_transition_naming_callee_and_parameter() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg data = Buffer[2];\n    take(bytes: dat data);\n    return 0;\n}}\n"
    );
    let graph = graph(&source);
    let moved = events(&graph, "data");
    assert_eq!(kinds(&moved), ["moved"]);
    assert_eq!(moved[0]["from"], state("Active", "Mutable"));
    assert_eq!(moved[0]["to"], state("Moved", "Mutable"));
    assert_eq!(
        moved[0]["cause"],
        json!({"kind":"datArgument","callee":"take","parameter":"bytes"})
    );
    let line = source[..source.find("data);\n    return").unwrap()].matches('\n').count();
    assert_eq!(moved[0]["range"]["start"]["line"], line);
}

/// REQ-OWN-0082
#[test]
fn an_abs_view_is_frozen_then_released() {
    let source =
        "verb main() -> Int {\n    erg source = 1;\n    abs view = ref source;\n    return 0;\n}\n";
    let graph = graph(source);
    let history = events(&graph, "source");
    assert_eq!(kinds(&history), ["frozen", "released"]);
    assert_eq!(history[0]["to"]["access"]["state"], "Frozen");
    assert_eq!(history[0]["cause"]["kind"], "view");
    assert!(history[0]["cause"]["borrowId"].is_u64());
    assert_eq!(history[1]["from"], history[0]["to"]);
    assert_eq!(history[1]["to"], state("Active", "Mutable"));
    assert_eq!(history[1]["cause"]["kind"], "viewEnded");
}

/// REQ-OWN-0082
#[test]
fn an_ins_loan_is_loaned_then_returned() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg value = 0;\n    update(slot: ins value);\n    return value;\n}}\n"
    );
    let graph = graph(&source);
    let history = events(&graph, "value");
    assert_eq!(kinds(&history), ["loaned", "returned"]);
    assert_eq!(history[0]["to"]["access"]["state"], "Suspended");
    assert_eq!(
        history[0]["cause"],
        json!({"kind":"loan","callee":"update","parameter":"slot","loanId":0})
    );
    assert_eq!(history[1]["to"], state("Active", "Mutable"));
    assert_eq!(history[1]["cause"], json!({"kind":"loanEnded","loanId":0}));
}

/// REQ-OWN-0082
#[test]
fn an_if_that_moves_in_one_branch_restores_the_owner_in_the_other() {
    let source = format!(
        "{PRELUDE}verb main(abs flag: Bool) -> Int {{\n    erg data = Buffer[2];\n    if flag {{\n        take(bytes: dat data);\n        return 0;\n    }} else {{\n        observe(bytes: abs data);\n    }}\n    return 1;\n}}\n"
    );
    let graph = graph(&source);
    let history = events(&graph, "data");
    let kinds = kinds(&history);
    assert!(kinds.contains(&"moved") && kinds.contains(&"restored"), "{kinds:?}");
    let restored = history.iter().find(|event| event["kind"] == "restored").unwrap();
    assert_eq!(restored["cause"], json!({"kind":"branchStart","construct":"if"}));
    assert_eq!(restored["to"], state("Active", "Mutable"));
    assert!(
        kinds.iter().position(|kind| *kind == "moved")
            < kinds.iter().position(|kind| *kind == "restored")
    );
}

/// REQ-OWN-0082
#[test]
fn an_if_that_moves_and_breaks_is_moved_restored_then_joined_after_the_loop() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg data = Buffer[2];\n    erg count = 0;\n    loop {{\n        count += 1;\n        if count > 2 {{\n            take(bytes: dat data);\n            break;\n        }}\n    }}\n    return 0;\n}}\n"
    );
    let graph = graph(&source);
    let history = events(&graph, "data");
    assert_eq!(kinds(&history), ["moved", "restored", "joined"]);
    assert_eq!(history[1]["cause"], json!({"kind":"branchStart","construct":"if"}));
    assert_eq!(history[1]["to"], state("Active", "Mutable"));
    assert_eq!(history[2]["cause"], json!({"kind":"branchJoin","construct":"loop"}));
    assert_eq!(history[2]["to"], state("Moved", "Mutable"));
}

/// REQ-OWN-0082
#[test]
fn an_explicit_drop_is_a_dropped_transition() {
    let source =
        "verb main() -> Int {\n    erg first = Buffer[2];\n    drop(first);\n    return 0;\n}\n";
    let graph = graph(source);
    let history = events(&graph, "first");
    assert_eq!(kinds(&history), ["dropped"]);
    assert_eq!(history[0]["to"], state("Dropped", "Mutable"));
    assert_eq!(history[0]["cause"], json!({"kind":"explicitDrop"}));
}

const SCALAR_PROGRAM: &str = "verb read(abs n: Int) -> Int {\n    return 0;\n}\nverb take_number(erg n: Int) -> Int {\n    return n;\n}\nverb bump(ins n: Int) {\n    n += 1;\n}\nverb main() -> Int {\n    erg count = 1;\n    erg flag = true;\n    erg wide: u64 = 7;\n    erg text = \"t\";\n    erg buffer = Buffer[2];\n    take_number(n: erg count);\n    read(n: abs count);\n    bump(n: ins count);\n    return count;\n}\n";

/// REQ-COPY-0027, REQ-COPY-0034
#[test]
fn a_binding_node_says_whether_its_type_is_a_scalar() {
    let graph = graph(SCALAR_PROGRAM);
    for (name, scalar) in
        [("count", true), ("flag", true), ("wide", true), ("text", true), ("buffer", false)]
    {
        let node = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["kind"] == "binding" && node["name"] == name)
            .unwrap();
        assert_eq!(node["scalar"], scalar, "{name}");
    }
}

/// REQ-COPY-0027, REQ-COPY-0017, REQ-OWN-0082
#[test]
fn a_scalar_passed_with_erg_abs_and_ins_has_no_ownership_event() {
    let graph = graph(SCALAR_PROGRAM);
    let history = events(&graph, "count");
    for event in &history {
        assert_eq!(event["to"]["ownership"], "Active", "{event}");
        assert!(matches!(event["kind"].as_str(), Some("loaned" | "returned")), "{event}");
    }
    assert!(events(&graph, "flag").is_empty());
    assert!(events(&graph, "wide").is_empty());
}

/// REQ-OWN-0082
#[test]
fn the_transitions_are_ordered_by_binding_and_stable_between_requests() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg first = Buffer[2];\n    erg second = Buffer[2];\n    take(bytes: dat second);\n    take(bytes: dat first);\n    return 0;\n}}\n"
    );
    let graph = graph(&source);
    assert_eq!(graph, self::graph(&source));
    let order: Vec<(String, String)> = graph["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["node"].as_str().unwrap().to_owned(),
                entry["source"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let first = node_id(&graph, "first");
    let second = node_id(&graph, "second");
    let position = |entry: (&str, &str)| {
        order.iter().position(|(node, source)| (node.as_str(), source.as_str()) == entry).unwrap()
    };
    assert!(position((&first, "semantic-analysis")) < position((&first, "ownership-history")));
    assert!(position((&first, "ownership-history")) < position((&second, "semantic-analysis")));
    assert!(position((&second, "semantic-analysis")) < position((&second, "ownership-history")));
}

/// REQ-OWN-0082
#[test]
fn a_document_that_is_not_open_answers_empty_transitions() {
    let output = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","id":2,"method":"actus/memoryGraph","params":{"textDocument":{"uri":"file:///tmp/never-opened.act","version":1}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let response = response_with_id(&output, 2);
    assert_eq!(response["result"]["state"], "unavailable");
    assert_eq!(response["result"]["transitions"], json!([]));
}
