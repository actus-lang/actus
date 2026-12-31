//! The method of a role and a verb of the module can have one name. The editor finds the callee of
//! a call by the record of the analysis, and lists each callee that is possible without a record.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, response_with_id, run_lsp, temp_root};

const MANIFEST: &str =
    "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LOCKFILE: &str = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";

/// The declaration of the role, that of its performance and the verb of the same name.
const IN_ROLE: usize = 1;
const IN_PERFORMANCE: usize = 3;
const VERB: usize = 9;

/// `bump` is a method of `Counter`, which `C` performs, and a verb of the module for `D`. The calls
/// are at the lines 10 (a type parameter), 11 (a `dynamic` participant), 15 (`C`) and 16 (`D`).
const MAIN: &str = "\
struct C { n: Int, }
role Counter { verb bump(abs self: Self) -> Int; }
perform Counter for C {
    verb bump(abs self: C) -> Int {
        erg local = self.n + 1;
        return local;
    }
}
struct D { n: Int, }
verb bump(abs self: D) -> Int { return self.n; }
verb any[T: Counter](abs item: T) -> Int { return bump(self: abs item); }
verb held(abs item: dynamic Counter) -> Int { return bump(self: abs item); }
verb main() -> Int {
    erg c = C { n: 1, };
    erg d = D { n: 1, };
    erg one = bump(self: abs c);
    erg two = bump(self: abs d);
    return one + two + any(item: abs c) + held(item: abs c);
}
";

fn package(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = temp_root().with_file_name(format!("actus-lsp-role-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (path, text) in [("Actus.toml", MANIFEST), ("Actus.lock", LOCKFILE)].iter().chain(files) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }
    root
}

/// Whether `actus check` accepts the package at `root`.
fn checks(root: &Path) -> bool {
    let mut check = std::process::Command::new(env!("CARGO_BIN_EXE_actus"));
    let output = check.args(["check", "src/main.act"]).current_dir(root).output();
    output.expect("run actus check").status.success()
}

/// The place of the name `name` in the line `line` of `source`.
fn name_at(source: &str, line: usize, name: &str) -> Value {
    let text = source.lines().nth(line).expect("the line");
    json!({ "line": line, "character": text.find(name).expect("the name in the line") })
}

/// The answer to `method` at `position` of the first of `files`, which are all open.
fn answer(files: &[(&Path, &str)], method: &str, position: &Value, more: &Value) -> Value {
    let mut messages = vec![json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})];
    messages.extend(files.iter().map(|(path, text)| {
        let document = json!({"uri": file_uri(path), "version": 1, "text": text});
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument": document}})
    }));
    let mut params = json!({"textDocument": {"uri": file_uri(files[0].0)}, "position": position});
    for (key, value) in more.as_object().expect("more parameters") {
        params[key] = value.clone();
    }
    messages.push(json!({"jsonrpc":"2.0","id":2,"method":method,"params":params}));
    messages.push(json!({"jsonrpc":"2.0","id":99,"method":"shutdown","params":null}));
    messages.push(json!({"jsonrpc":"2.0","method":"exit","params":null}));
    response_with_id(&run_lsp(messages), 2)["result"].clone()
}

/// [`answer`] for the package that holds `main` alone, at the first `bump` of the line `line`.
fn answer_in_main(name: &str, main: &str, line: usize, method: &str, more: &Value) -> Value {
    let root = package(name, &[("src/main.act", main)]);
    let path = root.join("src/main.act");
    let answer = answer(&[(&path, main)], method, &name_at(main, line, "bump"), more);
    let _ = fs::remove_dir_all(root);
    answer
}

/// The lines of the locations of an answer: one, a list, or none.
fn lines(answer: &Value) -> Vec<usize> {
    let line = |one: &Value| one["range"]["start"]["line"].as_u64().expect("a line") as usize;
    match answer {
        Value::Array(all) => all.iter().map(line).collect(),
        Value::Null => Vec::new(),
        one => vec![line(one)],
    }
}

/// The lines that the edits of a rename change, over every file; none when no rename is offered.
fn changed_lines(answer: &Value) -> Vec<usize> {
    let Some(changes) = answer["changes"].as_object() else { return Vec::new() };
    let mut changed = changes.values().flat_map(lines).collect::<Vec<_>>();
    changed.sort_unstable();
    changed
}

fn nothing() -> Value {
    json!({})
}

/// REQ-DIAG-0036
#[test]
fn a_call_goes_to_the_method_or_the_verb_that_it_reaches() {
    let root = package("reached", &[("src/main.act", MAIN)]);
    assert!(checks(&root), "the package of these tests checks");
    let _ = fs::remove_dir_all(root);
    let reached = [(10, IN_ROLE), (11, IN_ROLE), (15, IN_PERFORMANCE), (16, VERB)];
    for (call, declaration) in reached {
        for method in ["textDocument/definition", "textDocument/declaration"] {
            let answer = answer_in_main("reached", MAIN, call, method, &nothing());
            assert_eq!(lines(&answer), [declaration], "line {call}: {method} {answer}");
        }
    }
}

/// REQ-DIAG-0036
#[test]
fn the_name_of_a_method_in_its_declaration_is_the_method() {
    for declaration in [IN_ROLE, IN_PERFORMANCE] {
        let method = "textDocument/definition";
        let answer = answer_in_main("declared", MAIN, declaration, method, &nothing());
        assert_eq!(lines(&answer), [declaration], "{answer}");
    }
}

/// REQ-DIAG-0018
#[test]
fn a_binding_inside_a_performance_is_not_the_role() {
    let root = package("binding", &[("src/main.act", MAIN)]);
    let path = root.join("src/main.act");
    let position = name_at(MAIN, 5, "local");
    let answer = answer(&[(&path, MAIN)], "textDocument/definition", &position, &nothing());
    assert_eq!(lines(&answer), [] as [usize; 0], "{answer}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0036
#[test]
fn hover_and_signature_help_show_the_callee_of_the_call() {
    let shown = [
        (10, "role Counter", "bump(abs self: Self) -> Int"),
        (15, "perform Counter for C", "bump(abs self: C) -> Int"),
    ];
    for (call, holder, form) in shown {
        let hover = answer_in_main("shown", MAIN, call, "textDocument/hover", &nothing());
        let contents = hover["contents"]["value"].as_str().expect("contents");
        assert!(contents.contains(&format!("{holder}\nverb {form}")), "{contents}");
    }
    let root = package("shown", &[("src/main.act", MAIN)]);
    let path = root.join("src/main.act");
    for (call, form) in [(15, "bump(abs self: C) -> Int"), (16, "bump(abs self: D) -> Int")] {
        let position = name_at(MAIN, call, "self");
        let method = "textDocument/signatureHelp";
        let help = answer(&[(&path, MAIN)], method, &position, &nothing());
        let labels = help["signatures"].as_array().expect("signatures").iter();
        let labels = labels.map(|one| one["label"].as_str().expect("label")).collect::<Vec<_>>();
        assert_eq!(labels, [form], "line {call}");
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0036
#[test]
fn a_rename_of_a_method_leaves_the_verb_of_the_same_name_alone() {
    let name = json!({"newName": "raise"});
    let method = [IN_ROLE, IN_PERFORMANCE, 10, 11, 15];
    for place in method {
        let answer = answer_in_main("rename", MAIN, place, "textDocument/rename", &name);
        assert_eq!(changed_lines(&answer), method, "from line {place}: {answer}");
        let every = json!({"context": {"includeDeclaration": true}});
        let answer = answer_in_main("rename", MAIN, place, "textDocument/references", &every);
        assert_eq!(lines(&answer), method, "from line {place}: {answer}");
    }
    for place in [VERB, 16] {
        let answer = answer_in_main("rename", MAIN, place, "textDocument/rename", &name);
        assert_eq!(changed_lines(&answer), [VERB, 16], "from line {place}: {answer}");
    }
}

/// The text after the edits of a rename in it, which are in the order of the text.
fn renamed(text: &str, uri: &str, answer: &Value) -> String {
    let mut lines = text.lines().map(str::to_owned).collect::<Vec<_>>();
    let edits = answer["changes"][uri].as_array().map(Vec::as_slice).unwrap_or_default();
    for edit in edits.iter().rev() {
        let place = |end: &str| {
            let number = |part: &str| edit["range"][end][part].as_u64().expect("a number") as usize;
            (number("line"), number("character"))
        };
        let ((line, start), (_, end)) = (place("start"), place("end"));
        lines[line].replace_range(start..end, edit["newText"].as_str().expect("the new name"));
    }
    lines.join("\n")
}

/// The module in front of a name, `Self` and a variant lead to the same declaration, and none of them
/// is its name.
///
/// REQ-DIAG-0018, REQ-DIAG-0036
#[test]
fn a_rename_changes_the_name_of_the_declaration_alone() {
    let shapes = "open struct Voice { n: Int, }\nopen role Speak { verb say(abs self: Self) -> Int; }\n\
                  open perform Speak for Voice { verb say(abs self: Voice) -> Int { return self.n; } }\n\
                  open verb voice(erg n: Int) -> Voice { return Voice { n: n, }; }\n\
                  open enum Loud { High, Low(Int), }\n";
    let main = "import { shapes };\nverb held(abs v: shapes::Voice) -> Int { return v.n; }\n\
                verb main() -> Int {\n    erg v = shapes::voice(n: 1);\n    \
                erg l = shapes::Loud.High;\n    return held(v: abs v);\n}\n";
    let root = package("path", &[("src/main.act", main), ("src/shapes/shapes.act", shapes)]);
    assert!(checks(&root), "the package is accepted before the rename");
    let (main_path, shapes_path) = (root.join("src/main.act"), root.join("src/shapes/shapes.act"));
    let in_main = [(main_path.as_path(), main), (shapes_path.as_path(), shapes)];
    let in_shapes = [in_main[1], in_main[0]];
    for (name, line, new_name) in
        [("Voice", 0, "Sound"), ("voice", 3, "sound"), ("Loud", 4, "Noise")]
    {
        let place = name_at(shapes, line, name);
        let new_name = json!({"newName": new_name});
        let answer = answer(&in_shapes, "textDocument/rename", &place, &new_name);
        for (path, text) in in_main {
            fs::write(path, renamed(text, &file_uri(path), &answer)).expect("write file");
        }
        assert_eq!(answer["changes"].as_object().map(|files| files.len()), Some(2), "{answer}");
        assert!(checks(&root), "{name}: {answer}");
        for (path, text) in in_main {
            fs::write(path, text).expect("write file");
        }
    }
    for (files, line, name) in
        [(in_main, 1, "shapes"), (in_main, 3, "shapes"), (in_shapes, 1, "Self")]
    {
        let place = name_at(files[0].1, line, name);
        let answer = answer(&files, "textDocument/rename", &place, &json!({"newName": "sound"}));
        assert_eq!(answer, Value::Null, "{name} at line {line}");
    }
    let variant = name_at(main, 4, "High");
    let renamed = answer(&in_main, "textDocument/rename", &variant, &json!({"newName": "Noise"}));
    assert_eq!(renamed, Value::Null);
    let declared = answer(&in_main, "textDocument/definition", &variant, &json!({}));
    assert_eq!(lines(&declared), [4], "{declared}");
    let _ = fs::remove_dir_all(root);
}

/// A file has one address: a source root `.` adds nothing to it.
///
/// REQ-DIAG-0018
#[test]
fn a_file_under_the_source_root_dot_has_the_address_that_the_client_gave_it() {
    let manifest = format!("{MANIFEST}source_root = \".\"\n");
    let tools = "open verb twice(erg n: Int) -> Int { return n * 2; }\n";
    let main = "import { tools };\nverb main() -> Int { return tools::twice(n: 2); }\n";
    let files = [("Actus.toml", manifest.as_str()), ("main.act", main), ("tools/tools.act", tools)];
    let root = package("dot", &files);
    let (main_path, tools_path) = (root.join("main.act"), root.join("tools/tools.act"));
    let both = [(main_path.as_path(), main), (tools_path.as_path(), tools)];
    let place = name_at(main, 1, "twice");
    for method in ["definition", "declaration"] {
        let answer = answer(&both, &format!("textDocument/{method}"), &place, &json!({}));
        assert_eq!(answer["uri"], file_uri(&tools_path), "{method}: {answer}");
    }
    let answer = answer(&both, "textDocument/rename", &place, &json!({"newName": "double"}));
    assert_eq!(changed_lines(&answer), [0, 1], "{answer}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0036
#[test]
fn a_method_is_renamed_only_when_every_file_that_declares_it_is_open() {
    let module = "\
open struct C { n: Int, }
open role Counter { verb bump(abs self: Self) -> Int; }
open perform Counter for C { verb bump(abs self: C) -> Int { return self.n; } }
open verb make() -> C { return C { n: 1, }; }
";
    let main = "\
import m;
verb main() -> Int {
    erg c = m::make();
    return bump(self: abs c);
}
";
    let root = package("open", &[("src/main.act", main), ("src/m/m.act", module)]);
    assert!(checks(&root), "the package checks");
    let (main_path, module_path) = (root.join("src/main.act"), root.join("src/m/m.act"));
    let position = name_at(main, 3, "bump");
    let name = json!({"newName": "raise"});
    let rename = "textDocument/rename";
    let alone = answer(&[(&main_path, main)], rename, &position, &name);
    assert_eq!(alone, Value::Null);
    let both = [(main_path.as_path(), main), (module_path.as_path(), module)];
    let answer = answer(&both, rename, &position, &name);
    assert_eq!(lines(&answer["changes"][file_uri(&main_path)]), [3], "{answer}");
    assert_eq!(lines(&answer["changes"][file_uri(&module_path)]), [1, 2], "{answer}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0037
#[test]
fn a_call_without_a_record_shows_each_callee_that_is_possible() {
    let rejected = format!("{MAIN}verb wrong() -> Int {{ return true; }}\n");
    let root = package("rejected", &[("src/main.act", &rejected)]);
    assert!(!checks(&root), "the package is rejected");
    let path = root.join("src/main.act");
    let possible = [VERB, IN_ROLE, IN_PERFORMANCE];
    let method = "textDocument/definition";
    let answer_of = |line: usize| answer_in_main("rejected", &rejected, line, method, &nothing());
    assert_eq!(lines(&answer_of(15)), possible);
    assert_eq!(lines(&answer_of(IN_PERFORMANCE)), [IN_PERFORMANCE]);
    let hover = answer_in_main("rejected", &rejected, 15, "textDocument/hover", &nothing());
    let contents = hover["contents"]["value"].as_str().expect("contents");
    for form in ["verb bump(abs self: D)", "role Counter\n", "perform Counter for C\n"] {
        assert!(contents.contains(form), "{form}: {contents}");
    }
    let position = name_at(&rejected, 15, "self");
    let help = "textDocument/signatureHelp";
    let help = answer(&[(&path, &rejected)], help, &position, &nothing());
    assert_eq!(help["signatures"].as_array().map(Vec::len), Some(3), "{help}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0037
#[test]
fn no_rename_is_offered_while_a_call_without_a_record_can_name_the_declaration() {
    let rejected = format!("{MAIN}verb wrong() -> Int {{ return true; }}\n");
    let name = json!({"newName": "raise"});
    for place in [IN_ROLE, IN_PERFORMANCE, VERB, 15, 16] {
        let answer = answer_in_main("refused", &rejected, place, "textDocument/rename", &name);
        assert_eq!(answer, Value::Null, "line {place}");
    }
    let every = json!({"context": {"includeDeclaration": true}});
    let answer = answer_in_main("refused", &rejected, VERB, "textDocument/references", &every);
    assert_eq!(lines(&answer), [VERB], "{answer}");
}

/// REQ-DIAG-0037
#[test]
fn a_method_of_an_imported_module_is_a_possible_callee() {
    let module = "\
open struct C { n: Int, }
open role Counter { verb bump(abs self: Self) -> Int; }
open perform Counter for C { verb bump(abs self: C) -> Int { return self.n; } }
open verb make() -> C { return C { n: 1, }; }
";
    let main = "\
import m;
verb main() -> Bool {
    erg c = m::make();
    return bump(self: abs c);
}
";
    let root = package("imported", &[("src/main.act", main), ("src/m/m.act", module)]);
    assert!(!checks(&root), "the package is rejected");
    let path = root.join("src/main.act");
    let position = name_at(main, 3, "bump");
    let found = answer(&[(&path, main)], "textDocument/definition", &position, &nothing());
    assert_eq!(lines(&found), [1, 2], "{found}");
    assert_eq!(found[0]["uri"], file_uri(&root.join("src/m/m.act")));
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0036
#[test]
fn the_call_hierarchy_of_a_method_holds_its_own_calls() {
    let root = package("hierarchy", &[("src/main.act", MAIN)]);
    let path = root.join("src/main.act");
    let open = [(path.as_path(), MAIN)];
    let place = name_at(MAIN, 15, "bump");
    let items = answer(&open, "textDocument/prepareCallHierarchy", &place, &nothing());
    assert_eq!(items[0]["selectionRange"]["start"]["line"], IN_PERFORMANCE, "{items}");
    assert_eq!(items[0]["detail"], "perform Counter for C", "{items}");
    let item = json!({ "item": items[0] });
    let incoming = answer(&open, "callHierarchy/incomingCalls", &place, &item);
    let places = incoming.as_array().expect("calls").iter();
    let places = places.map(|call| call["fromRanges"][0]["start"]["line"].clone());
    assert_eq!(places.collect::<Vec<_>>(), [json!(15)], "{incoming}");
    let main = json!({"item": {"name": "main", "uri": file_uri(&path)}});
    let outgoing = answer(&open, "callHierarchy/outgoingCalls", &place, &main);
    let entered = outgoing.as_array().expect("calls").iter();
    let entered = entered.map(|call| call["to"]["range"]["start"]["line"].as_u64());
    assert_eq!(entered.collect::<Vec<_>>(), [Some(3), Some(9), Some(10), Some(11)]);
    let _ = fs::remove_dir_all(root);
}
