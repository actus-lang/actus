//! ADR-0140: the language server analyzes the files of a library package, whose
//! root is `src/lib.act`, and never looks for `src/main.act`.

use std::fs;
use std::path::Path;

use serde_json::json;

use crate::lsp_support::{file_uri, run_lsp};

const MANIFEST: &str = "[package]\nname = \"geometry\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n";
const ROOT: &str =
    "\"\"\"Root of the library.\"\"\"\n\n\"\"\"Re-export the shapes module.\"\"\"\nopen shapes;\n";
const FACADE: &str =
    "\"\"\"The shapes module.\"\"\"\n\n\"\"\"Re-export the area operation.\"\"\"\nopen area;\n";
const AREA: &str = "\"\"\"\nDoubles a length.\n\nInputs: `length` is observed.\nOutputs: twice the length.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb double(abs length: Int) -> Int {\n    return \"wrong\";\n}\n";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    fs::write(path, text).expect("write file");
}

/// REQ-PKG-0060
#[test]
fn the_language_server_analyzes_the_files_of_a_library() {
    let root = std::env::temp_dir().join(format!("actus-lsp-library-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    write(&root, "Actus.toml", MANIFEST);
    write(&root, "src/lib.act", ROOT);
    write(&root, "src/shapes/shapes.act", FACADE);
    write(&root, "src/shapes/area.act", AREA);
    let open = |path: &str, text: &str| json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(&root.join(path)),"version":1,"text":text}}});
    let messages = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":file_uri(&root)}}),
        open("src/lib.act", ROOT),
        open("src/shapes/area.act", AREA),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let output = run_lsp(messages);
    assert!(output.contains("E1026"), "the broken module is reported: {output}");
    assert!(!output.contains("E1105") && !output.contains("main.act"), "{output}");
    let _ = fs::remove_dir_all(&root);
}
