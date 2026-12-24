use std::fs;

use serde_json::json;

use crate::lsp_support::{file_uri, response_with_id, run_lsp, temp_root};

#[test]
fn lsp_recovers_incomplete_source_at_document_end() {
    let uri = "file:///tmp/actus-lsp-incomplete.act";
    let source = "verb main() { erg answer = 1;";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":7,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("E0004"), "missing EOF diagnostic: {stdout}");
    assert!(stdout.contains("complete the declaration"), "missing recovery hint: {stdout}");
    assert!(stdout.contains("\"character\":29"), "EOF range was not recovered: {stdout}");
}

#[test]
fn lsp_keeps_lexical_and_type_diagnostics_stable() {
    let lexical_uri = "file:///tmp/actus-lsp-lexical.act";
    let type_uri = "file:///tmp/actus-lsp-type.act";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":lexical_uri,"version":1,"text":"verb main() { @ }"}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":type_uri,"version":1,"text":"verb main() -> Int { return \"wrong\"; }"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("E0001"), "missing lexical code: {stdout}");
    assert!(stdout.contains("E1026"), "missing semantic code: {stdout}");
}

#[test]
fn lsp_reports_metadata_contract_diagnostics() {
    let fault_uri = "file:///tmp/actus-lsp-fault-metadata.act";
    let external_uri = "file:///tmp/actus-lsp-external-test-metadata.act";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":fault_uri,"version":1,"text":"meta fault(\"flush_failure\") verb main() -> Int { return 0; }"}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":external_uri,"version":1,"text":"meta test extern \"C\" verb native_test() -> Int;"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"code\":\"E0016\""), "fault diagnostic missing: {stdout}");
    assert!(stdout.contains("\"code\":\"E0017\""), "external test diagnostic missing: {stdout}");
}

#[test]
fn lsp_accepts_effect_contracts_without_erasing_metadata() {
    let uri = "file:///tmp/actus-lsp-effect-metadata.act";
    let source = "role Writer { meta effect(\"filesystem\") verb write(abs self: Self); }\nmeta effect(\"network\") extern \"C\" verb host() -> Int;\n";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"diagnostics\":[]"), "effect metadata was rejected: {stdout}");
}

#[test]
fn lsp_preserves_capability_contracts_and_reports_unavailable_targets() {
    let valid_uri = "file:///tmp/actus-lsp-capability-valid.act";
    let invalid_uri = "file:///tmp/actus-lsp-capability-invalid.act";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":valid_uri,"version":1,"text":"meta capability(\"posix.cloexec\") verb open_secure() -> Int { return 0; }"}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":invalid_uri,"version":1,"text":"meta capability(\"windows.file_identity\") verb inspect() -> Int { return 0; }"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"diagnostics\":[]"), "valid capability was rejected: {stdout}");
    assert!(
        stdout.contains("\"code\":\"E1132\""),
        "capability target diagnostic missing: {stdout}"
    );
}

#[test]
fn lsp_accepts_deterministic_contracts() {
    let uri = "file:///tmp/actus-lsp-deterministic-metadata.act";
    let source = "meta deterministic verb stable() -> Int { return 0; }\n";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"diagnostics\":[]"), "deterministic metadata was rejected: {stdout}");
}

#[test]
fn lsp_accepts_realtime_contracts() {
    let uri = "file:///tmp/actus-lsp-realtime-metadata.act";
    let source = "meta realtime verb tick() -> Int { for erg index: u32 in 0u32..4u32 { if index == 2u32 { break; } } return 0; }\n";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"diagnostics\":[]"), "realtime metadata was rejected: {stdout}");
}

#[test]
fn lsp_reports_bounded_contract_diagnostics() {
    let uri = "file:///tmp/actus-lsp-bounded-metadata.act";
    let source = "meta bounded(max_iterations: 2u32) verb bounded() -> Int { for erg index: u32 in 0u32..4u32 { } return 0; }\n";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"code\":\"E1130\""), "bounded diagnostic missing: {stdout}");
}

#[test]
fn lsp_accepts_statement_conditionals_and_type_directed_integer_indexing() {
    let uri = "file:///tmp/actus-lsp-ergonomics.act";
    let source = "verb main() -> Int { erg values: Array[u8, 2] = Array[u8, 2](); erg index: u32 = 0; loop { if index >= 1 { break; } values[index] = 41; index += 1; } return (values[0] + 1) as Int; }";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"diagnostics\":[]"), "valid ergonomics were rejected: {stdout}");
}

#[test]
fn lsp_analyzes_nested_child_documents_through_the_outer_facade() {
    let root = temp_root();
    let child = root.join("src/app/runtime");
    fs::create_dir_all(&child).expect("create nested module directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"nested-lsp\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "import app;\nverb main() -> Int { return 0; }\n")
        .expect("write package entry");
    fs::write(root.join("src/app/app.act"), "open runtime;\n").expect("write parent facade");
    fs::write(child.join("runtime.act"), "open engine;\n").expect("write child facade");
    let engine = child.join("engine.act");
    let source = "open verb runtime_value() -> Int { return 42; }\n";
    fs::write(&engine, source).expect("write nested implementation");
    let uri = file_uri(&engine);
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(!stdout.contains("E1108"), "nested child was treated as a root: {stdout}");
    assert!(stdout.contains("\"diagnostics\":[]"), "nested child diagnostics failed: {stdout}");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn lsp_reports_pack_storage_contracts_with_stable_codes_and_spans() {
    let uri = "file:///tmp/actus-lsp-pack-diagnostics.act";
    let source = "pack Control { erg storage: Array[u16, 2]; layout little; fields { erg first: u8 at 0; } }\n";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"code\":\"E1070\""), "storage diagnostic missing: {stdout}");
    assert!(
        stdout.contains("pack `Control` requires unsigned fixed storage"),
        "storage message missing: {stdout}"
    );
    assert!(stdout.contains("\"range\":{\"end\":{\"character\":41,\"line\":0},\"start\":{\"character\":28,\"line\":0}"), "storage span drifted: {stdout}");
}

#[test]
fn lsp_publishes_current_version_and_clears_after_replacement_and_close() {
    let uri = "file:///tmp/actus-lsp-versioned.act";
    let invalid = "verb main() { @ }";
    let valid = "verb main() -> Int { return 1; }";
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":3,"text":invalid}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":4},"contentChanges":[{"text":valid}]}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":uri}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    assert!(stdout.contains("\"version\":3"), "open version missing: {stdout}");
    assert!(stdout.contains("\"version\":4"), "replacement version missing: {stdout}");
    assert!(stdout.contains("\"diagnostics\":[]"), "clear notification missing: {stdout}");
    assert_eq!(
        stdout.matches("\"code\":\"E0001\"").count(),
        1,
        "stale lexical result was republished: {stdout}"
    );
    let _ = response_with_id(&stdout, 2);
}

fn stack_limit_document(root: &std::path::Path, target: &str) -> String {
    let source = "meta stack_limit(bytes: 256u32)\nverb main() {\n}\n";
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"stack-lsp\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), source).expect("write package entry");
    let uri = file_uri(&root.join("src/main.act"));
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"initializationOptions":{"target":target}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":source}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    run_lsp(messages.to_vec())
}

#[test]
fn lsp_reports_an_unsupported_stack_limit_target() {
    let root = temp_root();
    let stdout = stack_limit_document(&root, "aarch64-unknown-linux-gnu");
    assert!(stdout.contains("\"code\":\"E1863\""), "stack_limit target error missing: {stdout}");
    assert!(stdout.contains("aarch64-unknown-linux-gnu"), "target not named: {stdout}");
    let _ = fs::remove_dir_all(root);
}

/// No target has the machine proof of ADR-0103 yet, so the editor reports a Cortex-M target as
/// `check` does. The backend of the package is named, so this is the LLVM build's expectation.
///
/// REQ-EFF-0012
#[cfg(feature = "llvm")]
#[test]
fn lsp_reports_a_cortex_m_stack_limit_as_unproved_for_llvm() {
    let root = temp_root();
    let stdout = stack_limit_document(&root, "thumbv7em-none-eabihf");
    assert!(stdout.contains("\"code\":\"E1863\""), "stack_limit target error missing: {stdout}");
    assert!(stdout.contains("thumbv7em-none-eabihf"), "target not named: {stdout}");
    let _ = fs::remove_dir_all(root);
}

/// A compiler built with Cranelift alone cannot prove a frame size for any
/// Cortex-M target, so the editor reports `E1863` there as `check` does.
#[cfg(all(feature = "cranelift", not(feature = "llvm")))]
#[test]
fn lsp_reports_a_cortex_m_stack_limit_as_unsupported_for_cranelift() {
    let root = temp_root();
    let stdout = stack_limit_document(&root, "thumbv7em-none-eabihf");
    assert!(stdout.contains("\"code\":\"E1863\""), "stack_limit target error missing: {stdout}");
    assert!(stdout.contains("cranelift"), "backend not named: {stdout}");
    let _ = fs::remove_dir_all(root);
}

/// The `publishDiagnostics` of `main` in a project with the module `local`.
fn local_module_diagnostics(main: &str) -> String {
    let root = temp_root();
    fs::create_dir_all(root.join("src/local")).expect("create module directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"import-targets\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/local/local.act"), "open parts;\n").expect("write facade");
    fs::write(root.join("src/local/parts.act"), "open verb four() -> Int { return 4; }\n")
        .expect("write module file");
    let entry = root.join("src/main.act");
    fs::write(&entry, main).expect("write package entry");
    let uri = file_uri(&entry);
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":main}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let stdout = run_lsp(messages.to_vec());
    let _ = fs::remove_dir_all(root);
    stdout
}

/// REQ-MOD-0015, REQ-MOD-0018
#[test]
fn lsp_reports_imports_that_name_a_declaration_or_select_a_missing_one() {
    let path = local_module_diagnostics("import local::four;\nverb main() -> Int { return 0; }\n");
    assert!(path.contains("\"code\":\"E1158\""), "path through a verb: {path}");
    assert!(path.contains("`four` is a verb that `local` exports, not a module"), "{path}");
    assert!(!path.contains("E1108"), "{path}");
    let selection =
        local_module_diagnostics("import { local { fourr } };\nverb main() -> Int { return 0; }\n");
    assert!(selection.contains("\"code\":\"E1159\""), "missing selection: {selection}");
    assert!(selection.contains("did you mean `four`?"), "{selection}");
}
