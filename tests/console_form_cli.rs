//! `E1154` and its fixes (ADR-0084, bug #155 step A): the console verbs of `std::io` and the
//! forms of `print` and `eprint` that step B changes, as `actus check --format json` offers them
//! and as `actus fix` applies them.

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
        "{import}\n\nverb main() -> Int {{\n    erg text: String = \"t\";\n    erg bytes = Buffer[0];\n    append(bytes, 65);\n{body}\n    return 0;\n}}\n"
    )
}

const OPEN_IO: &str = "import {\n    open std::io,\n};";
const QUALIFIED_IO: &str = "import std::io;";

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

/// The `E1154` of the program, its single fix applied to the source, and the applicability of it.
fn fixed_once(source: &str) -> (String, String) {
    let root = project("fixed-once", source);
    let diagnostics = diagnostics(&root);
    let first = diagnostics.first().expect("a diagnostic");
    assert_eq!(first["code"], "E1154", "{first}");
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

/// REQ-STD-0006
#[test]
fn each_console_verb_of_std_io_is_fixed_to_its_intrinsic_with_the_same_argument() {
    let forms = [
        ("println(abs text);", "println(string: abs text);"),
        ("println(text: abs text);", "println(string: abs text);"),
        ("print_int(value: 4);", "println(int: 4);"),
        ("printlnb(text: abs bytes);", "println(buffer: abs bytes);"),
        ("io::eprintln(buffer: abs bytes);", "eprintln(buffer: abs bytes);"),
        ("eprint_int(value: 4);", "eprintln(int: 4);"),
        ("printb(text: abs bytes);", "print(buffer: abs bytes);"),
        ("io::eprint(buffer: abs bytes);", "eprint(buffer: abs bytes);"),
    ];
    for (written, expected) in forms {
        let source = program(OPEN_IO, &format!("    {written}"));
        let (fixed, applicability) = fixed_once(&source);
        assert_eq!(fixed, program(OPEN_IO, &format!("    {expected}")), "{written}");
        assert_eq!(applicability, "safe", "{written}");
    }
}

/// REQ-STD-0006
#[test]
fn a_call_through_the_module_path_loses_the_path_in_its_fix() {
    let source = program(QUALIFIED_IO, "    io::println(text: abs text);");
    let (fixed, applicability) = fixed_once(&source);
    assert_eq!(fixed, program(QUALIFIED_IO, "    println(string: abs text);"));
    assert_eq!(applicability, "safe");
}

/// REQ-STD-0006
#[test]
fn a_console_verb_is_recognized_under_an_alias_of_the_module() {
    let source = program("import std::io as console;", "    console::printlnb(text: abs bytes);");
    let (fixed, _) = fixed_once(&source);
    assert_eq!(fixed, program("import std::io as console;", "    println(buffer: abs bytes);"));
}

/// REQ-STD-0006
#[test]
fn a_verb_of_the_program_with_the_name_of_a_console_verb_is_not_reported() {
    let source = "verb print_int(erg value: Int) -> Int {\n    return value;\n}\n\nverb main() -> Int {\n    return print_int(value: 4);\n}\n";
    check_is_clean(source);
}

/// REQ-STD-0006
#[test]
fn a_console_call_whose_result_is_used_has_a_review_fix() {
    let bodies = [
        "    erg shown = printlnb(text: abs bytes);",
        "    case dat println(text: abs text) {\n        Result.Ok(_) => {},\n        Result.Err(_) => {},\n    };",
    ];
    for body in bodies {
        let source = program(OPEN_IO, body);
        let (fixed, applicability) = fixed_once(&source);
        assert_ne!(fixed, source, "{body}");
        assert_eq!(applicability, "review", "{body}");
    }
}

/// REQ-STD-0006
#[test]
fn a_returned_result_of_a_console_verb_has_a_review_fix() {
    let source = format!(
        "{OPEN_IO}\n\nverb show(abs text: String) -> Result[Int, IoError] {{\n    return println(text: abs text);\n}}\n\nverb main() -> Int {{\n    return 0;\n}}\n"
    );
    let (fixed, applicability) = fixed_once(&source);
    assert!(fixed.contains("return println(string: abs text);"), "{fixed}");
    assert_eq!(applicability, "review");
}

/// REQ-STD-0005
#[test]
fn print_and_eprint_are_fixed_to_println_and_eprintln_with_the_same_arguments() {
    let forms = [
        ("print(string: abs text);", "println(string: abs text);"),
        ("print(int: 4);", "println(int: 4);"),
        ("print(byte: 7u8);", "println(byte: 7u8);"),
        ("print(bool: true);", "println(bool: true);"),
        ("print(format: \"n={}\", int: 4);", "println(format: \"n={}\", int: 4);"),
        ("eprint(string: abs text);", "eprintln(string: abs text);"),
        ("eprint(int: 4);", "eprintln(int: 4);"),
        ("eprint(format: \"n={}\", bool: true);", "eprintln(format: \"n={}\", bool: true);"),
    ];
    for (written, expected) in forms {
        let source = program("", &format!("    {written}"));
        let (fixed, applicability) = fixed_once(&source);
        assert_eq!(fixed, program("", &format!("    {expected}")), "{written}");
        assert_eq!(applicability, "safe", "{written}");
    }
}

/// REQ-STD-0005
#[test]
fn the_error_of_a_console_call_spans_the_call_and_names_the_form() {
    let source = program("", "    print(int: 4);");
    let root = project("span", &source);
    let first = diagnostics(&root).remove(0);
    let start = first["span"]["start"].as_u64().expect("start") as usize;
    let end = first["span"]["end"].as_u64().expect("end") as usize;
    assert_eq!(&source[start..end], "print(int: 4)");
    assert!(first["message"].as_str().expect("message").contains("write `println(...)`"));
}

/// REQ-STD-0008
#[test]
fn the_calls_whose_output_does_not_change_are_not_reported() {
    let body = "    print(buffer: abs bytes);\n    eprint(buffer: abs bytes);\n    eprintln(buffer: abs bytes);\n    print(text: abs text);\n    flush();";
    check_is_clean(&program(OPEN_IO, body));
}

/// REQ-STD-0006, REQ-STD-0008
#[test]
fn eprint_and_eprintln_of_a_buffer_are_reported_only_with_a_module_path() {
    let source =
        program(OPEN_IO, "    io::eprintln(buffer: abs bytes);\n    eprintln(buffer: abs bytes);");
    let (fixed, _) = fixed_once(&source);
    assert_eq!(
        fixed,
        program(OPEN_IO, "    eprintln(buffer: abs bytes);\n    eprintln(buffer: abs bytes);")
    );
}

/// REQ-CLI-0001, REQ-STD-0005, REQ-STD-0006
#[test]
fn actus_fix_migrates_a_small_project_and_it_then_checks() {
    let body = "    print(string: abs text);\n    eprint(int: 4);\n    println(abs text);\n    print_int(value: 4);\n    printlnb(text: abs bytes);\n    printb(text: abs bytes);\n    io::eprint(buffer: abs bytes);";
    let root = project("migrate", &program(OPEN_IO, body));
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let expected = "    println(string: abs text);\n    eprintln(int: 4);\n    println(string: abs text);\n    println(int: 4);\n    println(buffer: abs bytes);\n    print(buffer: abs bytes);\n    eprint(buffer: abs bytes);";
    let migrated = fs::read_to_string(root.join("src/main.act")).expect("read source");
    assert_eq!(migrated, program(OPEN_IO, expected));
    check_is_clean(&migrated);
}

/// REQ-CLI-0001, REQ-STD-0006
#[test]
fn actus_fix_lists_the_review_fix_of_a_used_result_and_leaves_it() {
    let source = program(OPEN_IO, "    erg shown = printlnb(text: abs bytes);");
    let root = project("review", &source);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(text.contains("review fixes left"), "{text}");
    assert_eq!(fs::read_to_string(root.join("src/main.act")).expect("read source"), source);
}

/// REQ-STD-0007
#[test]
fn the_explain_document_of_e1154_says_it_is_retired_in_0_4_0() {
    let output = actus(&std::env::temp_dir(), &["explain", "E1154"]);
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(text.contains("retired in 0.4.0"), "{text}");
}
