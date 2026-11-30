//! The `fixes` of `actus check --format json` (ADR-0127): each fix is applied
//! from its last edit to its first, and `check` is run again.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const MANIFEST: &str =
    "[package]\nname = \"fixed\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-check-fixes-{name}-{}", unique_suffix()));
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

/// Takes the one fix of the first diagnostic with `code`, checks its
/// applicability and title, applies it, writes the file back and returns the
/// project root's source after the fix.
fn apply_only_fix(
    root: &Path,
    source: &str,
    code: &str,
    title: &str,
    applicability: &str,
) -> String {
    let diagnostic = first_diagnostic(root);
    assert_eq!(diagnostic["code"], code, "{diagnostic}");
    let fixes = diagnostic["fixes"].as_array().expect("fixes");
    assert_eq!(fixes.len(), 1, "{diagnostic}");
    assert_eq!(fixes[0]["title"], title);
    assert_eq!(fixes[0]["applicability"], applicability);
    let fixed = apply(source, &fixes[0]);
    fs::write(root.join("src/main.act"), &fixed).expect("write the fixed source");
    fixed
}

fn check_passes(root: &Path) {
    let output = actus(root, &["check"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
}

fn format_passes(root: &Path) {
    let output = actus(root, &["fmt", "--check", "src/main.act"]);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
}

fn assert_no_fix(source: &str, name: &str, code: &str) {
    let root = project(name, source);
    let diagnostic = first_diagnostic(&root);
    assert_eq!(diagnostic["code"], code, "{diagnostic}");
    assert_eq!(diagnostic["fixes"], serde_json::json!([]), "{diagnostic}");
}

const WILDCARD_FIRST: &str = "enum Color {\n    Red,\n    Green,\n}\n\nverb name(abs c: Color) -> Int {\n    return case c {\n        _ => 0,\n        Color.Red => 1,\n    };\n}\n\nverb main() {}\n";
const WILDCARD_LAST: &str = "verb name(abs flag: Bool) -> Int {\n    return case flag {\n        true => 1,\n        false => 0,\n        _ => 2,\n    };\n}\n\nverb main() {}\n";
const REPEATED_ARM: &str = "enum Color {\n    Red,\n    Green,\n}\n\nverb name(abs c: Color) -> Int {\n    return case c {\n        Color.Red => 1,\n        Color.Red => 2,\n        Color.Green => 3,\n    };\n}\n\nverb main() {}\n";

#[test]
fn e1046_removes_an_arm_after_a_wildcard() {
    let root = project("e1046-first", WILDCARD_FIRST);
    let fixed =
        apply_only_fix(&root, WILDCARD_FIRST, "E1046", "remove the unreachable arm", "review");
    assert!(!fixed.contains("Color.Red => 1"), "{fixed}");
    check_passes(&root);
    format_passes(&root);
}

#[test]
fn e1046_removes_a_wildcard_after_every_value() {
    let root = project("e1046-last", WILDCARD_LAST);
    let fixed =
        apply_only_fix(&root, WILDCARD_LAST, "E1046", "remove the unreachable arm", "review");
    assert!(!fixed.contains("_ => 2"), "{fixed}");
    check_passes(&root);
    format_passes(&root);
}

#[test]
fn e1047_removes_the_repeated_arm() {
    let root = project("e1047", REPEATED_ARM);
    let fixed = apply_only_fix(&root, REPEATED_ARM, "E1047", "remove the repeated arm", "review");
    assert!(!fixed.contains("=> 2"), "{fixed}");
    check_passes(&root);
    format_passes(&root);
}

const WRONG_ROLE: &str = "verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb main() {\n    erg a: Int = 2;\n    bump(value: abs a);\n}\n";
const VIEW_FOR_OWNER: &str = "verb take(erg buffer: Buffer) {\n    drop(buffer);\n}\n\nverb relay(abs held: Buffer) {\n    take(buffer: abs held);\n}\n\nverb main() {}\n";

#[test]
fn e1016_writes_the_role_the_parameter_declares() {
    let root = project("e1016", WRONG_ROLE);
    let fixed = apply_only_fix(&root, WRONG_ROLE, "E1016", "use `ins`", "review");
    assert!(fixed.contains("bump(value: ins a)"), "{fixed}");
    check_passes(&root);
}

#[test]
fn e1016_offers_no_role_the_argument_cannot_play() {
    assert_no_fix(VIEW_FOR_OWNER, "e1016-view", "E1016");
}

const MISSING_ROLE: &str = "verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb main() {\n    erg a: Int = 2;\n    bump(value: a);\n}\n";

#[test]
fn e1016_writes_the_role_the_call_left_out() {
    let root = project("e1016-missing", MISSING_ROLE);
    let fixed = apply_only_fix(&root, MISSING_ROLE, "E1016", "use `ins`", "review");
    assert!(fixed.contains("bump(value: ins a)"), "{fixed}");
    check_passes(&root);
}

const WRONG_PARAMETER: &str = "verb scale(abs value: Int, abs factor: Int) -> Int {\n    return value * factor;\n}\n\nverb main() {\n    erg a: Int = 2;\n    erg b: Int = 3;\n    println(int: scale(value: abs a, factr: abs b));\n}\n";

#[test]
fn e1012_renames_the_unknown_parameter() {
    let root = project("e1012", WRONG_PARAMETER);
    let fixed = apply_only_fix(&root, WRONG_PARAMETER, "E1012", "rename to `factor`", "safe");
    assert!(fixed.contains("factor: abs b"), "{fixed}");
    check_passes(&root);
}

#[test]
fn e1012_offers_nothing_for_two_equally_close_parameters() {
    let source = "verb pair(abs lefta: Int, abs leftb: Int, abs other: Int) -> Int {\n    return lefta + leftb + other;\n}\n\nverb main() {\n    erg a: Int = 2;\n    println(int: pair(leftc: abs a, other: abs a, third: abs a));\n}\n";
    assert_no_fix(source, "e1012-tie", "E1012");
}

#[test]
fn e1012_offers_nothing_when_no_parameter_is_close() {
    let source = WRONG_PARAMETER.replace("factr:", "zzzzzz:");
    assert_no_fix(&source, "e1012-far", "E1012");
}

#[test]
fn e1012_prefers_a_parameter_the_call_has_not_named() {
    let source = "verb pair(abs lefta: Int, abs leftb: Int) -> Int {\n    return lefta + leftb;\n}\n\nverb main() {\n    erg a: Int = 2;\n    println(int: pair(lefta: abs a, leftc: abs a));\n}\n";
    let root = project("e1012-unnamed", source);
    let fixed = apply_only_fix(&root, source, "E1012", "rename to `leftb`", "safe");
    assert!(fixed.contains("leftb: abs a"), "{fixed}");
    check_passes(&root);
}

const WRONG_FIELD_LITERAL: &str = "struct Size {\n    width: Int,\n    height: Int,\n}\n\nverb main() {\n    erg size: Size = Size { width: 1, heigth: 2, };\n}\n";
const WRONG_FIELD_ACCESS: &str = "struct Size {\n    width: Int,\n    height: Int,\n}\n\nverb main() {\n    erg size: Size = Size { width: 1, height: 2, };\n    println(int: size.heigth);\n}\n";

#[test]
fn e1031_renames_the_field_of_a_struct_literal() {
    let root = project("e1031-literal", WRONG_FIELD_LITERAL);
    let fixed = apply_only_fix(&root, WRONG_FIELD_LITERAL, "E1031", "rename to `height`", "safe");
    assert!(fixed.contains("height: 2"), "{fixed}");
    check_passes(&root);
}

#[test]
fn e1031_renames_the_field_of_a_field_access() {
    let root = project("e1031-access", WRONG_FIELD_ACCESS);
    let fixed = apply_only_fix(&root, WRONG_FIELD_ACCESS, "E1031", "rename to `height`", "safe");
    assert!(fixed.contains("size.height"), "{fixed}");
    check_passes(&root);
}

#[test]
fn e1031_offers_nothing_for_two_equally_close_fields() {
    let source = "struct Line {\n    lengtha: Int,\n    lengthb: Int,\n    depth: Int,\n}\n\nverb main() {\n    erg line: Line = Line { lengthc: 2, depth: 1, };\n}\n";
    assert_no_fix(source, "e1031-tie", "E1031");
}

#[test]
fn e1031_offers_nothing_when_no_field_is_close() {
    let source = WRONG_FIELD_LITERAL.replace("heigth", "zzzzzz");
    assert_no_fix(&source, "e1031-far", "E1031");
}

const WRONG_VARIANT: &str =
    "enum Color {\n    Red,\n    Green,\n}\n\nverb main() {\n    erg c: Color = Color.Gren;\n}\n";
const WRONG_VARIANT_PATTERN: &str = "enum Color {\n    Red,\n    Green,\n}\n\nverb name(abs c: Color) -> Int {\n    return case c {\n        Color.Red => 1,\n        Color.Gren => 2,\n    };\n}\n\nverb main() {}\n";

#[test]
fn e1040_renames_the_variant_of_a_constructor() {
    let root = project("e1040-constructor", WRONG_VARIANT);
    let fixed = apply_only_fix(&root, WRONG_VARIANT, "E1040", "rename to `Green`", "safe");
    assert!(fixed.contains("Color.Green;"), "{fixed}");
    check_passes(&root);
}

#[test]
fn e1040_renames_the_variant_of_a_pattern() {
    let root = project("e1040-pattern", WRONG_VARIANT_PATTERN);
    let fixed = apply_only_fix(&root, WRONG_VARIANT_PATTERN, "E1040", "rename to `Green`", "safe");
    assert!(fixed.contains("Color.Green =>"), "{fixed}");
    check_passes(&root);
}

#[test]
fn e1040_offers_nothing_for_two_equally_close_variants() {
    let source = "enum Level {\n    Higha,\n    Highb,\n}\n\nverb main() {\n    erg l: Level = Level.Highc;\n}\n";
    assert_no_fix(source, "e1040-tie", "E1040");
}

#[test]
fn e1040_offers_nothing_when_no_variant_is_close() {
    let source = WRONG_VARIANT.replace("Gren", "Zzzzzz");
    assert_no_fix(&source, "e1040-far", "E1040");
}

const MISSING_SEMICOLON: &str =
    "verb main() {\n    erg limit: Int = 10\n    erg other: Int = 20;\n}\n";
const MISSING_PAREN: &str = "verb main() {\n    erg limit: Int = (1 + 2;\n}\n";

#[test]
fn e0003_inserts_the_semicolon_after_the_previous_token() {
    let root = project("e0003-semicolon", MISSING_SEMICOLON);
    let fixed = apply_only_fix(&root, MISSING_SEMICOLON, "E0003", "insert `;`", "safe");
    assert!(fixed.contains("= 10;\n"), "{fixed}");
    check_passes(&root);
    format_passes(&root);
}

#[test]
fn e0003_inserts_the_closing_parenthesis() {
    let root = project("e0003-paren", MISSING_PAREN);
    let fixed = apply_only_fix(&root, MISSING_PAREN, "E0003", "insert `)`", "safe");
    assert!(fixed.contains("(1 + 2);"), "{fixed}");
    check_passes(&root);
}

#[test]
fn e0003_offers_nothing_when_several_tokens_could_follow() {
    assert_no_fix("verb main() {\n    erg limit: Int = ;\n}\n", "e0003-expression", "E0003");
}

#[test]
fn a_diagnostic_without_a_fix_has_an_empty_fixes_list() {
    let source = "verb finish(dat data: Buffer) {\n    drop(data);\n}\n\nverb main() {\n    erg data: Buffer = Buffer[4];\n    finish(data: dat data);\n    println(int: buffer_length(buffer: abs data));\n}\n";
    assert_no_fix(source, "no-fix", "E1005");
}

#[test]
fn an_edit_names_its_file_and_the_terminal_position() {
    let root = project("shape", MISSING_SEMICOLON);
    let diagnostic = first_diagnostic(&root);
    let edit = &diagnostic["fixes"][0]["edits"][0];
    assert_eq!(edit["source_path"], diagnostic["source_path"]);
    assert_eq!(edit["replacement"], ";");
    assert_eq!(edit["span"]["start"], edit["span"]["end"], "an insertion has an empty span");
    // `    erg limit: Int = 10` is 23 characters, so the insertion point is the
    // 24th column of line 2.
    assert_eq!(edit["start"], serde_json::json!({ "line": 2, "column": 24 }));
    assert_eq!(edit["end"], edit["start"]);
}

const INS_LOCAL: &str = "verb main() -> Int {\n    ins value: Int = 0;\n    return value;\n}\n";

/// REQ-VIEW-0090
#[test]
fn e1151_replaces_the_ins_keyword_by_erg() {
    let root = project("e1151", INS_LOCAL);
    let diagnostic = first_diagnostic(&root);
    let edit = &diagnostic["fixes"][0]["edits"][0];
    let (start, end) = (edit["span"]["start"].as_u64().unwrap(), edit["span"]["end"].as_u64());
    assert_eq!(&INS_LOCAL[start as usize..end.unwrap() as usize], "ins");
    assert_eq!(edit["replacement"], "erg");
    let fixed = apply_only_fix(&root, INS_LOCAL, "E1151", "declare it with `erg`", "safe");
    assert_eq!(fixed, INS_LOCAL.replace("ins value", "erg value"));
    check_passes(&root);
}

const INS_LOCAL_CALLED: &str = "verb bump(ins value: Int) {\n    value += 1;\n}\n\nverb main() -> Int {\n    ins n: Int = 0;\n    bump(value: n);\n    return n;\n}\n";

/// REQ-CLI-0009, REQ-VIEW-0090
#[test]
fn e1151_also_writes_ins_at_the_calls_that_relied_on_the_old_inference() {
    let root = project("e1151-calls", INS_LOCAL_CALLED);
    let diagnostic = first_diagnostic(&root);
    assert_eq!(diagnostic["code"], "E1151", "{diagnostic}");
    assert_eq!(diagnostic["fixes"][0]["edits"].as_array().expect("edits").len(), 2, "{diagnostic}");
    let fixed = apply_only_fix(&root, INS_LOCAL_CALLED, "E1151", "declare it with `erg`", "safe");
    assert_eq!(
        fixed,
        INS_LOCAL_CALLED.replace("ins n", "erg n").replace("value: n", "value: ins n")
    );
    check_passes(&root);
}

const OMITTED_DAT: &str = "verb consume(dat packet: Buffer) {\n    drop(packet);\n}\n\nverb main() {\n    erg buffer: Buffer = Buffer[4];\n    consume(packet: buffer);\n}\n";
const OMITTED_DAT_FIELD: &str = "struct Holder {\n    erg payload: Buffer,\n}\n\nverb consume(dat packet: Buffer) {\n    drop(packet);\n}\n\nverb main() {\n    erg holder = Holder { payload: Buffer[4], };\n    consume(packet: holder.payload);\n}\n";
const OMITTED_ERG: &str = "verb hold(erg held: Buffer) {\n    drop(held);\n}\n\nverb main() {\n    erg buffer: Buffer = Buffer[4];\n    hold(held: buffer);\n}\n";

/// The one edit of the first diagnostic: a pure insertion of `role` at the
/// start of `argument` in `source`.
fn assert_role_insertion(root: &Path, source: &str, argument: &str, role: &str) {
    let diagnostic = first_diagnostic(root);
    assert_eq!(diagnostic["code"], "E1016", "{diagnostic}");
    let edit = &diagnostic["fixes"][0]["edits"][0];
    let at = source.find(argument).expect("the argument") as u64;
    assert_eq!(edit["span"], serde_json::json!({ "start": at, "end": at }), "{diagnostic}");
    assert_eq!(edit["replacement"], role);
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn e1016_writes_dat_before_an_omitted_binding_as_a_safe_fix() {
    let root = project("e1016-omitted-dat", OMITTED_DAT);
    assert_role_insertion(&root, OMITTED_DAT, "buffer);", "dat ");
    let fixed = apply_only_fix(&root, OMITTED_DAT, "E1016", "use `dat`", "safe");
    assert!(fixed.contains("consume(packet: dat buffer)"), "{fixed}");
    check_passes(&root);
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn e1016_writes_dat_before_an_omitted_field_path_as_a_safe_fix() {
    let root = project("e1016-omitted-field", OMITTED_DAT_FIELD);
    assert_role_insertion(&root, OMITTED_DAT_FIELD, "holder.payload);", "dat ");
    let fixed = apply_only_fix(&root, OMITTED_DAT_FIELD, "E1016", "use `dat`", "safe");
    assert!(fixed.contains("consume(packet: dat holder.payload)"), "{fixed}");
    check_passes(&root);
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn e1016_writes_erg_before_an_omitted_binding_as_a_safe_fix() {
    let root = project("e1016-omitted-erg", OMITTED_ERG);
    assert_role_insertion(&root, OMITTED_ERG, "buffer);", "erg ");
    let fixed = apply_only_fix(&root, OMITTED_ERG, "E1016", "use `erg`", "safe");
    assert!(fixed.contains("hold(held: erg buffer)"), "{fixed}");
    check_passes(&root);
}
