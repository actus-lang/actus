//! The console forms that ADR-0084 replaced and their fixes (bug #155 step B, bug #197): the unlabelled
//! console calls, as `actus check --format json` offers their fixes and as `actus fix` applies them,
//! and the removed `std::io` console verbs, which have no special handling since `E1154` was retired.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const MANIFEST: &str = "[package]\nname = \"consoled\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// A project with the standard library and `main` as its source.
fn project(name: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-console-form-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create directory");
    fs::write(root.join("Actus.toml"), MANIFEST).expect("write manifest");
    fs::write(root.join("src/main.act"), main).expect("write source");
    let lock = actus(&root, &["lock"]);
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    root
}

/// The program with `body` as the body of `verb main`, with an `io` import in the form `import`.
fn program(import: &str, body: &str) -> String {
    format!(
        "{import}\n\nverb main() -> Int {{\n    erg text: String = \"t\";\n    erg bytes = Buffer[0];\n    append(ins bytes, 65);\n{body}\n    return 0;\n}}\n"
    )
}

const OPEN_IO: &str = "import {\n    open std::io,\n};";

fn diagnostics(root: &Path) -> Vec<Value> {
    let output = actus(root, &["check", "--format", "json"]);
    let document: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    document["diagnostics"].as_array().expect("diagnostics").clone()
}

/// Applies the edits of `fix` to `source`, from the last to the first.
fn apply(source: &str, fix: &Value) -> String {
    let mut result = source.to_owned();
    for edit in fix["edits"].as_array().expect("edits").iter().rev() {
        let start = edit["span"]["start"].as_u64().expect("start") as usize;
        let end = edit["span"]["end"].as_u64().expect("end") as usize;
        result.replace_range(start..end, edit["replacement"].as_str().expect("replacement"));
    }
    result
}

/// The first diagnostic of the program is `code`; its single fix applied to the source, and the
/// applicability of the fix.
fn fixed_once_with(source: &str, code: &str) -> (String, String) {
    let root = project("fixed-once", source);
    let diagnostics = diagnostics(&root);
    let first = diagnostics.first().expect("a diagnostic");
    assert_eq!(first["code"], code, "{first}");
    let fixes = first["fixes"].as_array().expect("fixes");
    assert_eq!(fixes.len(), 1, "{first}");
    (
        apply(source, &fixes[0]),
        fixes[0]["applicability"].as_str().expect("applicability").to_owned(),
    )
}

fn check_is_clean(source: &str) {
    let root = project("clean", source);
    let output = actus(&root, &["check"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-STD-0015
#[test]
fn a_verb_of_the_program_with_the_name_of_a_console_verb_is_not_reported() {
    let source = "verb print_int(erg value: Int) -> Int {\n    return value;\n}\n\nverb main() -> Int {\n    return print_int(value: 4);\n}\n";
    check_is_clean(source);
}

/// REQ-STD-0015, BUG-0197
#[test]
fn a_removed_console_call_whose_result_is_used_is_still_an_error() {
    let forms = [
        ("    erg shown = printlnb(text: abs bytes);", "E1069"),
        (
            "    case dat println(text: abs text) {\n        Result.Ok(_) => {},\n        Result.Err(_) => {},\n    };",
            "E1141",
        ),
    ];
    for (body, code) in forms {
        let first = first_diagnostic(&program(OPEN_IO, body));
        assert_eq!(first["code"], code, "{body}");
        assert_eq!(first["fixes"].as_array().map(Vec::len), Some(0), "{body}");
    }
}

/// REQ-STD-0015, BUG-0197
#[test]
fn the_error_of_a_removed_console_verb_is_an_unknown_verb_over_the_call() {
    let source = program(OPEN_IO, "    print_int(value: 4);");
    let first = first_diagnostic(&source);
    let start = first["span"]["start"].as_u64().expect("start") as usize;
    let end = first["span"]["end"].as_u64().expect("end") as usize;
    assert_eq!(&source[start..end], "print_int(value: 4)");
    assert_eq!(first["code"], "E1069");
    assert_eq!(first["message"], "unknown verb `print_int`");
}

/// REQ-STD-0014
#[test]
fn the_console_calls_of_the_new_api_are_not_reported() {
    let body = "    print(buffer: abs bytes);\n    eprint(buffer: abs bytes);\n    eprintln(buffer: abs bytes);\n    print(string: abs text);\n    eprint(int: 4);\n    flush();";
    check_is_clean(&program(OPEN_IO, body));
}

/// REQ-STD-0015, BUG-0197
#[test]
fn eprint_and_eprintln_of_a_buffer_are_reported_only_with_a_module_path() {
    let source =
        program(OPEN_IO, "    io::eprintln(buffer: abs bytes);\n    eprintln(buffer: abs bytes);");
    let first = first_diagnostic(&source);
    assert_eq!(first["code"], "E1069");
    assert_eq!(first["message"], "unknown verb `io::eprintln`");
    let bare = program(OPEN_IO, "    eprintln(buffer: abs bytes);");
    check_is_clean(&bare);
}

/// REQ-STD-0017, BUG-0197
#[test]
fn an_unlabelled_print_is_fixed_to_the_console_call_of_its_type_and_is_safe() {
    let forms = [
        ("print(abs text);", "println(string: abs text);"),
        ("print(4);", "println(int: 4);"),
        ("print(true);", "println(bool: true);"),
        ("print(abs bytes);", "print(buffer: abs bytes);"),
        ("eprint(abs text);", "eprintln(string: abs text);"),
        ("eprint(abs bytes);", "eprint(buffer: abs bytes);"),
    ];
    for (written, expected) in forms {
        let source = program("", &format!("    {written}"));
        let (fixed, applicability) = fixed_once_with(&source, "E1021");
        assert_eq!(fixed, program("", &format!("    {expected}")), "{written}");
        assert_eq!(applicability, "safe", "{written}");
    }
}

/// REQ-CLI-0001, REQ-STD-0017
#[test]
fn actus_fix_migrates_unlabelled_prints_and_the_project_then_checks() {
    let root = project(
        "unlabelled",
        &program("", "    print(abs text);\n    eprint(4);\n    print(abs bytes);"),
    );
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let migrated = fs::read_to_string(root.join("src/main.act")).expect("read source");
    let expected =
        "    println(string: abs text);\n    eprintln(int: 4);\n    print(buffer: abs bytes);";
    assert_eq!(migrated, program("", expected));
    check_is_clean(&migrated);
}

/// REQ-STD-0017
#[test]
fn an_unlabelled_println_is_fixed_to_the_label_of_its_type_and_is_safe() {
    let forms = [
        ("println(abs text);", "println(string: abs text);"),
        ("println(4);", "println(int: 4);"),
        ("println(true);", "println(bool: true);"),
        ("println(abs bytes);", "println(buffer: abs bytes);"),
        ("eprintln(abs text);", "eprintln(string: abs text);"),
        ("eprintln(4);", "eprintln(int: 4);"),
    ];
    for (written, expected) in forms {
        let source = program("", &format!("    {written}"));
        let (fixed, applicability) = fixed_once_with(&source, "E1021");
        assert_eq!(fixed, program("", &format!("    {expected}")), "{written}");
        assert_eq!(applicability, "safe", "{written}");
    }
}

/// REQ-CLI-0001, REQ-STD-0017
#[test]
fn actus_fix_migrates_unlabelled_printlns_and_the_project_then_checks() {
    let source = program("", "    println(abs text);\n    eprintln(4);\n    println(abs bytes);");
    let root = project("unlabelled-ln", &source);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let migrated = fs::read_to_string(root.join("src/main.act")).expect("read source");
    let expected =
        "    println(string: abs text);\n    eprintln(int: 4);\n    println(buffer: abs bytes);";
    assert_eq!(migrated, program("", expected));
    check_is_clean(&migrated);
}

/// The first diagnostic of `source` as `actus check --format json` prints it.
fn first_diagnostic(source: &str) -> Value {
    let root = project("first", source);
    diagnostics(&root).into_iter().next().expect("a diagnostic")
}

/// REQ-STD-0017, BUG-0197, REQ-DIAG-0028
#[test]
fn an_unlabelled_print_or_eprint_is_e1021_and_names_the_labelled_call() {
    let forms = [
        ("print(abs text);", "`print` names the kind of its value: write `println(string: abs x)`"),
        ("print(4);", "`print` names the kind of its value: write `println(int: x)`"),
        ("print(true);", "`print` names the kind of its value: write `println(bool: x)`"),
        ("print(abs bytes);", "`print` names the kind of its value: write `print(buffer: abs x)`"),
        (
            "eprint(abs text);",
            "`eprint` names the kind of its value: write `eprintln(string: abs x)`",
        ),
        ("eprint(4);", "`eprint` names the kind of its value: write `eprintln(int: x)`"),
        ("eprint(true);", "`eprint` names the kind of its value: write `eprintln(bool: x)`"),
        (
            "eprint(abs bytes);",
            "`eprint` names the kind of its value: write `eprint(buffer: abs x)`",
        ),
    ];
    for (written, message) in forms {
        let first = first_diagnostic(&program("", &format!("    {written}")));
        assert_eq!(first["code"], "E1021", "{written}");
        assert_eq!(first["message"], message, "{written}");
        assert_eq!(first["fixes"][0]["applicability"], "safe", "{written}");
    }
}

/// REQ-STD-0017, BUG-0197
#[test]
fn a_removed_std_io_console_verb_is_an_unknown_verb_or_parameter() {
    let forms = [
        ("import std::io;", "io::println(text: abs text);", "E1069", "unknown verb `io::println`"),
        ("import std::io;", "io::print_int(value: 4);", "E1069", "unknown verb `io::print_int`"),
        ("import std::io;", "io::eprint(buffer: abs bytes);", "E1069", "unknown verb `io::eprint`"),
        ("import std::io;", "io::flush();", "E1069", "unknown verb `io::flush`"),
        (OPEN_IO, "printlnb(text: abs bytes);", "E1069", "unknown verb `printlnb`"),
        (OPEN_IO, "print(text: abs text);", "E1012", "unknown parameter `text` in call to `print`"),
    ];
    for (import, written, code, message) in forms {
        let first = first_diagnostic(&program(import, &format!("    {written}")));
        assert_eq!(first["code"], code, "{written}");
        assert_eq!(first["message"], message, "{written}");
        assert_eq!(first["fixes"].as_array().map(Vec::len), Some(0), "{written}");
    }
}

/// REQ-STD-0007, BUG-0197
#[test]
fn the_code_e1154_is_retired_and_explain_says_so() {
    let output = actus(&std::env::temp_dir(), &["explain", "E1154"]);
    assert_eq!(output.status.code(), Some(2));
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(text.contains("`E1154` is a retired code"), "{text}");
}
