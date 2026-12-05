//! Definition, hover, references and rename of a package in which two modules each
//! declare a struct `Header` and the verbs `make` and `size`: the tools name a
//! declaration by its identity, show it qualified when its name has a twin, and give
//! every candidate of a name that two opened modules offer.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, position_after, response_with_id, run_lsp, temp_root};

const MANIFEST: &str =
    "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LOCKFILE: &str = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";

/// Both modules imported plainly: every use is qualified.
const QUALIFIED: &str = "import left;\nimport right;\n\n\"\"\"Adds the sizes of both modules.\"\"\"\nverb main() -> Int {\n    erg a: left::Header = left::make(n: abs 1);\n    erg b: right::Header = right::make(n: abs 2);\n    return left::size(h: abs a) + right::size(h: abs b);\n}\n";
/// Both modules opened: the unqualified names are ambiguous (E1155).
const OPENED: &str = "import { open left, open right };\n\n\"\"\"Uses names that two modules offer.\"\"\"\nverb main() -> Int {\n    erg a: Header = make(n: abs 1);\n    return size(h: abs a);\n}\n";
/// Only `left` imported: its names are unique in the package.
const UNIQUE: &str = "import left;\n\n\"\"\"Uses the one module.\"\"\"\nverb main() -> Int {\n    erg a: left::Header = left::make(n: abs 1);\n    return left::size(h: abs a);\n}\n";

fn module(name: &str, field: &str) -> String {
    format!(
        "\"\"\"Header of the {name} module.\"\"\"\nopen struct Header {{\n    {field}: Int,\n}}\n\n\"\"\"Makes a header of the {name} module.\"\"\"\nopen verb make(abs n: Int) -> Header {{\n    return Header {{ {field}: n }};\n}}\n\n\"\"\"Reads the size of a header of the {name} module.\"\"\"\nopen verb size(abs h: Header) -> Int {{\n    return h.{field};\n}}\n"
    )
}

fn project(main: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = temp_root().with_file_name(format!(
        "actus-lsp-identity-{}-{}",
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
    write("src/main.act", main);
    for (name, field) in [("left", "length"), ("right", "width")] {
        write(&format!("src/{name}/{name}.act"), "open body;\n");
        write(&format!("src/{name}/body.act"), &module(name, field));
    }
    root
}

/// The answer to `method` at the end of the first `marker` in `main`.
fn ask(root: &Path, main: &str, method: &str, marker: &str, extra: Value) -> Value {
    let path = root.join("src/main.act");
    let mut params =
        json!({"textDocument":{"uri":file_uri(&path)},"position":position_after(main, marker)});
    for (key, value) in extra.as_object().into_iter().flatten() {
        params[key] = value.clone();
    }
    let stdout = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(&path),"version":1,"text":main}}}),
        json!({"jsonrpc":"2.0","id":2,"method":method,"params":params}),
        json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let response = response_with_id(&stdout, 2);
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

fn hover_text(result: &Value) -> String {
    result["contents"]["value"].as_str().unwrap_or_else(|| panic!("no hover: {result}")).to_owned()
}

fn files_of(locations: &Value) -> Vec<String> {
    locations
        .as_array()
        .expect("several locations")
        .iter()
        .map(|location| {
            let uri = location["uri"].as_str().expect("uri");
            uri.rsplit("src/").next().expect("path").to_owned()
        })
        .collect()
}

/// REQ-DIAG-0019
///
/// An unqualified type that two opened modules offer has both definitions.
#[test]
fn definition_of_an_ambiguous_type_gives_every_candidate() {
    let root = project(OPENED);
    let result = ask(&root, OPENED, "textDocument/definition", "erg a: Header", json!({}));
    assert_eq!(files_of(&result), ["left/body.act", "right/body.act"], "{result}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0019
#[test]
fn definition_of_an_ambiguous_verb_gives_every_candidate() {
    let root = project(OPENED);
    for (marker, name) in [("= make", "make"), ("return size", "size")] {
        let result = ask(&root, OPENED, "textDocument/definition", marker, json!({}));
        assert_eq!(files_of(&result), ["left/body.act", "right/body.act"], "{name}: {result}");
        assert!(result[0]["documentation"].as_str().expect("doc").contains("left module"));
        assert!(result[1]["documentation"].as_str().expect("doc").contains("right module"));
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0019
#[test]
fn hover_of_an_ambiguous_name_lists_each_offer_and_the_qualified_spellings() {
    let root = project(OPENED);
    let text = hover_text(&ask(&root, OPENED, "textDocument/hover", "erg a: Header", json!({})));
    assert!(text.contains("`Header` is offered by `left` and `right`"), "{text}");
    assert!(text.contains("write `left::Header` or `right::Header`"), "{text}");
    assert!(
        text.contains("Header of the left module.") && text.contains("Header of the right module.")
    );
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0019
///
/// Nothing is renamed or counted for a name that two declarations answer.
#[test]
fn references_and_rename_of_an_ambiguous_name_answer_nothing() {
    let root = project(OPENED);
    let context = json!({"context":{"includeDeclaration":true}});
    let references = ask(&root, OPENED, "textDocument/references", "erg a: Header", context);
    assert_eq!(references, json!([]));
    let renamed =
        ask(&root, OPENED, "textDocument/rename", "erg a: Header", json!({"newName":"Frame"}));
    assert_eq!(renamed, Value::Null);
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0020
///
/// A verb and a type whose name has a twin in the package are shown qualified.
#[test]
fn hover_shows_the_qualified_name_of_a_declaration_that_has_a_twin() {
    let root = project(QUALIFIED);
    let hover =
        |marker: &str| hover_text(&ask(&root, QUALIFIED, "textDocument/hover", marker, json!({})));
    assert!(
        hover("left::make")
            .starts_with("```actus\nverb left::make(abs n: Int) -> left::Header\n```")
    );
    assert!(
        hover("right::size")
            .starts_with("```actus\nverb right::size(abs h: right::Header) -> Int\n```")
    );
    assert!(hover("right::Header").starts_with("```actus\nstruct right::Header\n```"));
    assert!(hover("right::Header").contains("Header of the right module."));
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0020
///
/// A declaration with no twin is shown as before.
#[test]
fn hover_of_a_unique_name_is_unchanged() {
    let root = project(UNIQUE);
    let hover =
        |marker: &str| hover_text(&ask(&root, UNIQUE, "textDocument/hover", marker, json!({})));
    assert_eq!(
        hover("left::make"),
        "```actus\nverb make(abs n: Int) -> Header\n```\n\nMakes a header of the left module."
    );
    assert_eq!(hover("left::Header"), "```actus\nstruct Header\n```\n\nHeader of the left module.");
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0019
///
/// A qualified name keeps one definition, the one of the module it names.
#[test]
fn definition_of_a_qualified_name_is_one_location() {
    let root = project(QUALIFIED);
    for (marker, file) in [("left::make", "left/body.act"), ("right::Header", "right/body.act")] {
        let result = ask(&root, QUALIFIED, "textDocument/definition", marker, json!({}));
        assert!(result["uri"].as_str().expect("one location").ends_with(file), "{result}");
    }
    let _ = fs::remove_dir_all(root);
}

fn signature_labels(result: &Value) -> Vec<String> {
    result["signatures"]
        .as_array()
        .unwrap_or_else(|| panic!("no signature help: {result}"))
        .iter()
        .map(|signature| signature["label"].as_str().expect("label").to_owned())
        .collect()
}

/// REQ-DIAG-0021
///
/// A call written after a module gets the signature of that module's verb, written
/// with the module when two modules declare the name.
#[test]
fn signature_help_of_a_qualified_call_is_the_verb_of_that_module() {
    let root = project(QUALIFIED);
    let help =
        |marker: &str| ask(&root, QUALIFIED, "textDocument/signatureHelp", marker, json!({}));
    let left = help("left::make(");
    assert_eq!(signature_labels(&left), ["left::make(abs n: Int) -> left::Header"]);
    assert_eq!(left["signatures"][0]["documentation"], "Makes a header of the left module.");
    assert_eq!(
        signature_labels(&help("right::size(")),
        ["right::size(abs h: right::Header) -> Int"]
    );
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0021
///
/// A verb with no twin keeps its plain spelling.
#[test]
fn signature_help_of_a_qualified_call_without_a_twin_is_plain() {
    let root = project(UNIQUE);
    let result = ask(&root, UNIQUE, "textDocument/signatureHelp", "left::make(", json!({}));
    assert_eq!(signature_labels(&result), ["make(abs n: Int) -> Header"]);
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0021
///
/// While the call is typed and the text does not parse, the imports of the program
/// that last parsed name the module.
#[test]
fn signature_help_of_a_qualified_call_in_broken_text_uses_the_last_program() {
    let root = project(QUALIFIED);
    let path = root.join("src/main.act");
    let broken = QUALIFIED.replace("left::make(n: abs 1);", "left::make(n: abs 1, ");
    let stdout = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(&path),"version":1,"text":QUALIFIED}}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":file_uri(&path),"version":2},"contentChanges":[{"text":broken}]}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/signatureHelp","params":{"textDocument":{"uri":file_uri(&path)},"position":position_after(&broken, "left::make(n: abs 1, ")}}),
        json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let result = response_with_id(&stdout, 2)["result"].clone();
    assert_eq!(signature_labels(&result), ["left::make(abs n: Int) -> left::Header"]);
    assert_eq!(result["activeParameter"], 1);
    let _ = fs::remove_dir_all(root);
}

/// A file that declares its own `make` and imports `left`.
const SHADOWED: &str = "import left;\n\n\"\"\"Makes a number of this file.\"\"\"\nverb make(abs k: Int) -> Int {\n    return k;\n}\n\n\"\"\"Calls both.\"\"\"\nverb main() -> Int {\n    erg a: left::Header = left::make(n: abs 1);\n    erg b: Int = other::make(k: abs 3);\n    return make(k: abs 2);\n}\n";

/// REQ-DIAG-0021
///
/// A call written after a module is the verb of that module, not the verb of the
/// same name that the file declares.
#[test]
fn signature_help_of_a_qualified_call_ignores_the_own_verb_of_the_same_name() {
    let root = project(SHADOWED);
    let result = ask(&root, SHADOWED, "textDocument/signatureHelp", "left::make(", json!({}));
    let labels = signature_labels(&result);
    assert!(labels[0].ends_with("make(abs n: Int) -> Header"), "{labels:?}");
    let _ = fs::remove_dir_all(root);
}

const FOREIGN_QUALIFIER: &str = "import left;\n\n\"\"\"Makes a number of this file.\"\"\"\nverb make(abs k: Int) -> Int {\n    return k;\n}\n\n\"\"\"Calls.\"\"\"\nverb main() -> Int {\n    erg b: Int = other::make(k: abs 3);\n    return make(k: abs 2);\n}\n";

/// REQ-DIAG-0021
///
/// A qualifier that is no import, and a call with no qualifier, keep the answer
/// by name in the file.
#[test]
fn signature_help_keeps_the_answer_by_name_without_an_import_qualifier() {
    let root = project(FOREIGN_QUALIFIER);
    for marker in ["other::make(", "return make("] {
        let result = ask(&root, FOREIGN_QUALIFIER, "textDocument/signatureHelp", marker, json!({}));
        assert_eq!(signature_labels(&result), ["make(abs k: Int) -> Int"], "{marker}");
    }
    let _ = fs::remove_dir_all(root);
}

/// `main` with a receiver `a` of the type of `left`, and `a.` being typed.
const MEMBER_LEFT: &str = "import left;\nimport right;\n\n\"\"\"Reads a member.\"\"\"\nverb main() -> Int {\n    erg a: left::Header = left::make(n: abs 1);\n    a.\n    return 0;\n}\n";
/// The same with the type of `right`.
const MEMBER_RIGHT: &str = "import left;\nimport right;\n\n\"\"\"Reads a member.\"\"\"\nverb main() -> Int {\n    erg a: right::Header = right::make(n: abs 2);\n    a.\n    return 0;\n}\n";

/// The labels of the fields (kind 5) that completion offers after `marker` in the
/// file `relative` of the package, which holds `text`.
fn fields_after(root: &Path, relative: &str, text: &str, marker: &str) -> Vec<String> {
    let path = root.join(relative);
    let stdout = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(&path),"version":1,"text":text}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{"textDocument":{"uri":file_uri(&path)},"position":position_after(text, marker)}}),
        json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let items = response_with_id(&stdout, 2)["result"].clone();
    let items = items.as_array().unwrap_or_else(|| panic!("no items: {items}")).clone();
    items
        .iter()
        .filter(|item| item["kind"] == 5)
        .filter_map(|item| item["label"].as_str().map(str::to_owned))
        .collect()
}

/// REQ-DIAG-0022
///
/// `a.` offers the fields of the struct that the type of `a` names, the one of the
/// module that declares it when two modules declare the name.
#[test]
fn member_completion_offers_the_fields_of_the_struct_of_that_module() {
    for (text, expected) in [(MEMBER_LEFT, "length"), (MEMBER_RIGHT, "width")] {
        let root = project(text);
        assert_eq!(fields_after(&root, "src/main.act", text, "    a.\n"), [expected]);
        let _ = fs::remove_dir_all(root);
    }
}

/// REQ-DIAG-0022
///
/// Inside a file of the module, an unqualified type is the module's own struct.
#[test]
fn member_completion_in_a_module_file_offers_the_fields_of_its_own_struct() {
    let root = project(UNIQUE);
    let text = "\"\"\"Reads a member.\"\"\"\nopen verb read(abs h: Header) -> Int {\n    h.\n    return 0;\n}\n";
    let body = format!("{}\n{text}", module("right", "width"));
    assert_eq!(fields_after(&root, "src/right/body.act", &body, "    h.\n"), ["width"]);
    let _ = fs::remove_dir_all(root);
}

/// `main` with `left` opened and an unqualified receiver type.
const MEMBER_OPENED: &str = "import { open left };\n\n\"\"\"Reads a member.\"\"\"\nverb main() -> Int {\n    erg a: Header = make(n: abs 1);\n    a.\n    return 0;\n}\n";

/// REQ-DIAG-0022
///
/// An unqualified type that no file of the document declares is the struct that an
/// `open` import exports.
#[test]
fn member_completion_offers_the_fields_of_a_struct_of_an_open_import() {
    let root = project(MEMBER_OPENED);
    assert_eq!(fields_after(&root, "src/main.act", MEMBER_OPENED, "    a.\n"), ["length"]);
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0022
///
/// The detail of a field names the struct with the module it was written after.
#[test]
fn member_completion_names_the_module_in_the_detail_of_a_field() {
    let root = project(MEMBER_RIGHT);
    let path = root.join("src/main.act");
    let stdout = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(&path),"version":1,"text":MEMBER_RIGHT}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{"textDocument":{"uri":file_uri(&path)},"position":position_after(MEMBER_RIGHT, "    a.\n")}}),
        json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let items = response_with_id(&stdout, 2)["result"].clone();
    let field = items
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["kind"] == 5)
        .unwrap_or_else(|| panic!("no field: {items}"));
    let detail = field["detail"].as_str().expect("detail");
    assert!(detail.starts_with("field of right::Header: "), "{detail}");
    let _ = fs::remove_dir_all(root);
}

/// A package in which both modules also declare `read`, a verb that takes the
/// struct of its own module as `self`.
fn project_with_readers(main: &str) -> PathBuf {
    let root = project(main);
    for (name, field) in [("left", "length"), ("right", "width")] {
        let body = root.join(format!("src/{name}/body.act"));
        let mut text = fs::read_to_string(&body).expect("read body");
        text.push_str(&format!(
            "\n\"\"\"Reads the {field} of the {name} header.\"\"\"\nopen verb read(abs self: Header) -> Int {{\n    return self.{field};\n}}\n"
        ));
        fs::write(body, text).expect("write body");
    }
    root
}

/// The `(label, detail)` of the receiver verbs (kind 3) that completion offers
/// after `a.` in `text`.
fn receiver_verbs(root: &Path, text: &str) -> Vec<(String, String)> {
    let path = root.join("src/main.act");
    let stdout = run_lsp(vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":file_uri(&path),"version":1,"text":text}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{"textDocument":{"uri":file_uri(&path)},"position":position_after(text, "    a.\n")}}),
        json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ]);
    let items = response_with_id(&stdout, 2)["result"].clone();
    items
        .as_array()
        .unwrap_or_else(|| panic!("no items: {items}"))
        .iter()
        .filter(|item| item["kind"] == 3 && item["data"]["kind"] == "receiver-verb")
        .map(|item| {
            (
                item["label"].as_str().expect("label").to_owned(),
                item["detail"].as_str().expect("detail").to_owned(),
            )
        })
        .collect()
}

/// REQ-DIAG-0022
///
/// The verb that takes the struct of the module as `self` is offered as a call
/// written after that module, and the verb of the other module is not.
#[test]
fn member_completion_offers_the_receiver_verb_of_that_module_as_a_qualified_call() {
    for (text, module) in [(MEMBER_LEFT, "left"), (MEMBER_RIGHT, "right")] {
        let root = project_with_readers(text);
        assert_eq!(
            receiver_verbs(&root, text),
            [("read".to_owned(), format!("{module}::read(self: abs a, )"))]
        );
        let _ = fs::remove_dir_all(root);
    }
}

/// A file with its own `make` and an error elsewhere, so that the package does
/// not check and no analysis answers: the name lookup is all there is.
const OWN_MAKE_UNCHECKED: &str = "import left;\n\n\"\"\"Makes three, in the program.\"\"\"\nverb make(abs n: Int) -> Int {\n    return 3;\n}\n\n\"\"\"Entry.\"\"\"\nverb main() -> Int {\n    erg flag: Bool = 1;\n    erg a: left::Header = left::make(n: abs 1);\n    return make(n: abs 2);\n}\n";

/// REQ-DIAG-0019
///
/// Without an analysis, hover of a name written after a module is that module's
/// declaration, not the file's own declaration of the name.
#[test]
fn hover_after_a_module_follows_the_qualifier_without_an_analysis() {
    let root = project(OWN_MAKE_UNCHECKED);
    let text = OWN_MAKE_UNCHECKED;
    let hover = hover_text(&ask(&root, text, "textDocument/hover", "left::make", json!({})));
    assert!(hover.starts_with("```actus\nverb make(abs n: Int) -> Header\n```"), "{hover}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0019
///
/// Without an analysis, definition of a name written after a module is that
/// module's declaration, not the file's own declaration of the name.
#[test]
fn definition_after_a_module_follows_the_qualifier_without_an_analysis() {
    let root = project(OWN_MAKE_UNCHECKED);
    let text = OWN_MAKE_UNCHECKED;
    let definition = ask(&root, text, "textDocument/definition", "left::make", json!({}));
    assert!(definition["uri"].as_str().expect("one location").ends_with("left/body.act"));
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0019
///
/// The same package: the unqualified name is still the file's own verb.
#[test]
fn hover_and_definition_of_an_unqualified_name_stay_the_own_verb_without_an_analysis() {
    let root = project(OWN_MAKE_UNCHECKED);
    let text = OWN_MAKE_UNCHECKED;
    let hover = hover_text(&ask(&root, text, "textDocument/hover", "return make", json!({})));
    assert!(hover.starts_with("```actus\nverb make(abs n: Int) -> Int\n```"), "{hover}");
    let definition = ask(&root, text, "textDocument/definition", "return make", json!({}));
    assert!(definition["uri"].as_str().expect("one location").ends_with("main.act"));
    let _ = fs::remove_dir_all(root);
}
