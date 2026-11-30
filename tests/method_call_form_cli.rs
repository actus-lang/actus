//! The method spelling `receiver.verb(...)` is rejected with `E1152` and fixed to the one
//! form (ADR-0134): the fix of `actus check --format json`, the rounds of `actus fix`, and the
//! refusal to run a program that still uses the spelling.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const MANIFEST: &str =
    "[package]\nname = \"spelled\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

const VERBS: &str = "struct C {\n    n: Int,\n}\n\n\
verb bump(ins self: C) -> Int {\n    self.n += 1;\n    return self.n;\n}\n\n\
verb peek(abs self: C) -> Int {\n    return self.n;\n}\n\n\
verb add(abs self: C, erg amount: Int, erg other: Int) -> Int {\n    return self.n + amount + other;\n}\n\n\
verb eat(dat self: C) -> Int {\n    return self.n;\n}\n\n\
verb make() -> C {\n    return C { n: 1, };\n}\n\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-method-form-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create directory");
    fs::write(root.join("Actus.toml"), MANIFEST).expect("write manifest");
    fs::write(root.join("src/main.act"), main).expect("write source");
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// The first diagnostic of `check --format json`.
fn first_diagnostic(root: &Path) -> Value {
    let output = actus(root, &["check", "--format", "json"]);
    let document: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    document["diagnostics"].as_array().expect("diagnostics").first().cloned().expect("a diagnostic")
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

/// The main of a program with `body` inside `verb main() -> Int`.
fn main_with(body: &str) -> String {
    format!("{VERBS}verb main() -> Int {{\n{body}\n    return 0;\n}}\n")
}

/// Checks that the first diagnostic is the `E1152` of the program, takes its one fix, checks the
/// applicability, applies it and returns the program after the fix.
fn fix_once(name: &str, source: &str, applicability: &str) -> (PathBuf, String) {
    let root = project(name, source);
    let diagnostic = first_diagnostic(&root);
    assert_eq!(diagnostic["code"], "E1152", "{diagnostic}");
    let fixes = diagnostic["fixes"].as_array().expect("fixes");
    assert_eq!(fixes.len(), 1, "{diagnostic}");
    assert_eq!(fixes[0]["applicability"], applicability, "{diagnostic}");
    let fixed = apply(source, &fixes[0]);
    fs::write(root.join("src/main.act"), &fixed).expect("write the fixed source");
    (root, fixed)
}

fn check_passes(root: &Path) {
    let output = actus(root, &["check"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_an_ins_receiver_writes_ins_and_is_safe() {
    let source = main_with("    erg c = C { n: 1, };\n    erg value = c.bump();");
    let (root, fixed) = fix_once("ins", &source, "safe");
    assert!(fixed.contains("erg value = bump(self: ins c);"), "{fixed}");
    check_passes(&root);
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_a_dat_receiver_writes_dat_and_is_safe() {
    let source = main_with("    erg c = C { n: 1, };\n    erg value = c.eat();");
    let (root, fixed) = fix_once("dat", &source, "safe");
    assert!(fixed.contains("erg value = eat(self: dat c);"), "{fixed}");
    check_passes(&root);
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_an_abs_view_receiver_writes_abs_and_is_safe() {
    let source =
        main_with("    erg c = C { n: 1, };\n    abs view = ref c;\n    erg value = view.peek();");
    let (root, fixed) = fix_once("abs", &source, "safe");
    assert!(fixed.contains("erg value = peek(self: abs view);"), "{fixed}");
    check_passes(&root);
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_an_abs_owner_receiver_needs_review() {
    let source = main_with("    erg c = C { n: 1, };\n    erg value = c.peek();");
    let (_, fixed) = fix_once("abs-owner", &source, "review");
    assert!(fixed.contains("erg value = peek(self: abs c);"), "{fixed}");
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_an_ambiguous_name_needs_review() {
    let source = "struct C {\n    n: Int,\n}\n\nrole Bumper {\n    verb bump(ins self: Self) -> Int;\n}\n\nperform Bumper for C {\n    verb bump(ins self: C) -> Int {\n        return 1;\n    }\n}\n\nverb bump(ins self: C) -> Int {\n    return 0;\n}\n\nverb main() -> Int {\n    erg c = C { n: 1, };\n    return c.bump();\n}\n";
    let (_, fixed) = fix_once("ambiguous", source, "review");
    assert!(fixed.contains("return bump(self: ins c);"), "{fixed}");
}

/// REQ-DIAG-0013
#[test]
fn the_fix_names_the_arguments_that_were_written_without_a_name() {
    let source = main_with(
        "    erg c = C { n: 1, };\n    abs view = ref c;\n    erg value = view.add(2, 3);",
    );
    let (root, fixed) = fix_once("labels", &source, "safe");
    assert!(fixed.contains("add(self: abs view, amount: 2, other: 3)"), "{fixed}");
    check_passes(&root);
}

/// REQ-DIAG-0013
#[test]
fn the_fix_keeps_the_names_that_were_written() {
    let source = main_with(
        "    erg c = C { n: 1, };\n    abs view = ref c;\n    erg value = view.add(other: 3, amount: 2);",
    );
    let (_, fixed) = fix_once("named", &source, "safe");
    assert!(fixed.contains("add(self: abs view, other: 3, amount: 2)"), "{fixed}");
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_an_arena_place_writes_the_arena_as_ins() {
    let source = "struct Node {\n    value: Int,\n}\n\nverb main() -> Int {\n    erg arena: Arena[64] = Arena[64]();\n    erg node = arena.place(value: Node { value: 1, });\n    return node.value;\n}\n";
    let (root, fixed) = fix_once("place", source, "safe");
    assert!(
        fixed.contains("erg node = place(arena: ins arena, value: Node { value: 1, });"),
        "{fixed}"
    );
    check_passes(&root);
}

/// REQ-DIAG-0013
#[test]
fn the_fix_of_a_buffer_view_writes_the_buffer_as_abs_and_names_the_bounds() {
    let source = "verb head(abs input: Buffer) -> abs Buffer {\n    return input.raw_slice(0, 1);\n}\n\nverb main() -> Int {\n    return 0;\n}\n";
    let (_, fixed) = fix_once("raw-slice", source, "safe");
    assert!(fixed.contains("return raw_slice(buffer: abs input, start: 0, length: 1);"), "{fixed}");
}

/// REQ-DIAG-0013, REQ-OWN-0080
#[test]
fn actus_fix_rewrites_every_method_call_and_the_result_checks_clean() {
    let source = main_with(
        "    erg c = C { n: 1, };\n    {\n        abs view = ref c;\n        erg first = view.add(1, 2);\n    }\n    erg second = make().eat();\n    erg third = c.bump();\n    erg fourth = c.eat();",
    );
    let root = project("fix-rounds", &source);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let fixed = fs::read_to_string(root.join("src/main.act")).expect("read the fixed source");
    for line in [
        "erg first = add(self: abs view, amount: 1, other: 2);",
        "erg second = eat(self: make());",
        "erg third = bump(self: ins c);",
        "erg fourth = eat(self: dat c);",
    ] {
        assert!(fixed.contains(line), "{line} in {fixed}");
    }
    check_passes(&root);
}

/// REQ-DIAG-0013, REQ-OWN-0080
#[test]
fn actus_fix_writes_a_chain_from_the_inside_out() {
    let source = "struct C {\n    n: Int,\n}\n\nverb again(dat self: C) -> C {\n    return self;\n}\n\nverb eat(dat self: C) -> Int {\n    return self.n;\n}\n\nverb main() -> Int {\n    erg c = C { n: 1, };\n    return c.again().again().eat();\n}\n";
    let root = project("fix-chain", source);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let fixed = fs::read_to_string(root.join("src/main.act")).expect("read the fixed source");
    assert!(fixed.contains("return eat(self: again(self: again(self: dat c)));"), "{fixed}");
    check_passes(&root);
}

/// REQ-DIAG-0013
#[test]
fn actus_fix_lists_a_review_fix_and_does_not_apply_it() {
    let source = main_with("    erg c = C { n: 1, };\n    erg value = c.peek();");
    let root = project("fix-review", &source);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(1), "{}", String::from_utf8_lossy(&output.stderr));
    let after = fs::read_to_string(root.join("src/main.act")).expect("read the source");
    assert_eq!(after, source);
}

/// REQ-OWN-0079
#[test]
fn a_program_with_the_method_spelling_is_not_run() {
    let source = format!(
        "{VERBS}verb main() -> Int {{\n    erg c = C {{ n: 1, }};\n    return c.bump();\n}}\n"
    );
    let root = project("not-run", &source);
    let output = actus(&root, &["run"]);
    assert_ne!(output.status.code(), Some(2), "the program must not have run");
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("E1152"), "{output:?}");
}
