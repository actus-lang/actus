//! The fixes of a discarded `Result` or `Option` (`E1120`, REQ-TYPE-0021): both are `review`
//! fixes, `actus check --format json` carries them, and `actus fix` lists them and applies
//! neither.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const MANIFEST: &str =
    "[package]\nname = \"fixed\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

/// A number no other call in this test process has used, so tests that run in parallel never
/// share a directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-unhandled-{name}-{}", unique_suffix()));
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

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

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

const PROPAGATING: &str = "verb fallible() -> Result[Int, Int] {\n    return Result[Int, Int].Ok(1);\n}\n\nverb main() -> Result[Int, Int] {\n    fallible();\n    return Result[Int, Int].Ok(2);\n}\n";
const FINAL: &str = "verb fallible() -> Result[Int, Int] {\n    return Result[Int, Int].Ok(1);\n}\n\nverb main() {\n    fallible();\n}\n";

/// REQ-TYPE-0021, BUG-0155
#[test]
fn the_fixes_of_a_discarded_result_are_review_and_each_one_makes_the_program_check() {
    let root = project("fixes", PROPAGATING);
    let diagnostic = first_diagnostic(&root);
    assert_eq!(diagnostic["code"], "E1120", "{diagnostic}");
    let fixes = diagnostic["fixes"].as_array().expect("fixes");
    assert_eq!(fixes.len(), 2, "{diagnostic}");
    let titles: Vec<_> = fixes.iter().map(|fix| fix["title"].as_str().unwrap()).collect();
    assert_eq!(
        titles,
        ["propagate the error with `?`", "discard the result explicitly with `drop(...)`"]
    );
    assert!(fixes.iter().all(|fix| fix["applicability"] == "review"), "{diagnostic}");
    for (fix, replacement) in fixes.iter().zip(["fallible()?;", "drop(fallible());"]) {
        let fixed = apply(PROPAGATING, fix);
        assert_eq!(fixed, PROPAGATING.replace("fallible();", replacement));
        fs::write(root.join("src/main.act"), &fixed).expect("write the fixed source");
        let output = actus(&root, &["check"]);
        assert_eq!(output.status.code(), Some(0), "{replacement}: {}", stdout(&output));
        fs::write(root.join("src/main.act"), PROPAGATING).expect("restore the source");
    }
}

/// REQ-TYPE-0021, BUG-0155
#[test]
fn a_verb_that_cannot_propagate_gets_only_the_explicit_discard() {
    let root = project("only-drop", FINAL);
    let diagnostic = first_diagnostic(&root);
    let fixes = diagnostic["fixes"].as_array().expect("fixes");
    assert_eq!(fixes.len(), 1, "{diagnostic}");
    assert_eq!(fixes[0]["applicability"], "review");
    assert_eq!(apply(FINAL, &fixes[0]), FINAL.replace("fallible();", "drop(fallible());"));
}

/// REQ-TYPE-0021, BUG-0155
#[test]
fn actus_fix_lists_the_fixes_of_a_discarded_result_and_applies_none() {
    let root = project("fix-lists", PROPAGATING);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert_eq!(fs::read_to_string(root.join("src/main.act")).unwrap(), PROPAGATING);
    let text = stdout(&output);
    assert!(text.contains("review fixes left (not applied):"), "{text}");
    assert!(text.contains("E1120 src/main.act:6:5: propagate the error with `?`"), "{text}");
    assert!(
        text.contains("E1120 src/main.act:6:5: discard the result explicitly with `drop(...)`"),
        "{text}"
    );
    assert!(text.contains("no fixes to apply"), "{text}");
}

const UNUSED_PROPAGATING: &str = "verb fallible() -> Result[Int, Int] {\n    return Result[Int, Int].Ok(1);\n}\n\nverb main() -> Result[Int, Int] {\n    erg outcome = fallible();\n    return Result[Int, Int].Ok(2);\n}\n";
const UNUSED_OPTION: &str = "verb maybe() -> Option[Int] {\n    return Option[Int].Some(1);\n}\n\nverb main() {\n    erg found = maybe();\n}\n";

/// REQ-TYPE-0024, BUG-0155
#[test]
fn the_fixes_of_an_unused_result_binding_replace_the_declaration_and_each_one_checks() {
    let root = project("unused-fixes", UNUSED_PROPAGATING);
    let diagnostic = first_diagnostic(&root);
    assert_eq!(diagnostic["code"], "E1120", "{diagnostic}");
    let fixes = diagnostic["fixes"].as_array().expect("fixes");
    let titles: Vec<_> = fixes.iter().map(|fix| fix["title"].as_str().unwrap()).collect();
    assert_eq!(
        titles,
        [
            "replace the unused binding with `?`",
            "replace the unused binding with an explicit `drop(...)`"
        ]
    );
    assert!(fixes.iter().all(|fix| fix["applicability"] == "review"), "{diagnostic}");
    let declaration = "erg outcome = fallible();";
    for (fix, replacement) in fixes.iter().zip(["fallible()?;", "drop(fallible());"]) {
        let fixed = apply(UNUSED_PROPAGATING, fix);
        assert_eq!(fixed, UNUSED_PROPAGATING.replace(declaration, replacement));
        fs::write(root.join("src/main.act"), &fixed).expect("write the fixed source");
        let output = actus(&root, &["check"]);
        assert_eq!(output.status.code(), Some(0), "{replacement}: {}", stdout(&output));
        fs::write(root.join("src/main.act"), UNUSED_PROPAGATING).expect("restore the source");
    }
}

/// REQ-TYPE-0024, BUG-0155
#[test]
fn an_unused_option_binding_is_offered_only_the_explicit_discard() {
    let root = project("unused-option", UNUSED_OPTION);
    let diagnostic = first_diagnostic(&root);
    assert_eq!(diagnostic["code"], "E1120", "{diagnostic}");
    let fixes = diagnostic["fixes"].as_array().expect("fixes");
    assert_eq!(fixes.len(), 1, "{diagnostic}");
    assert_eq!(fixes[0]["applicability"], "review");
    assert_eq!(
        apply(UNUSED_OPTION, &fixes[0]),
        UNUSED_OPTION.replace("erg found = maybe();", "drop(maybe());")
    );
}

/// REQ-TYPE-0024, BUG-0155
#[test]
fn actus_fix_lists_the_fixes_of_an_unused_binding_and_applies_none() {
    let root = project("unused-fix-lists", UNUSED_PROPAGATING);
    let output = actus(&root, &["fix"]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert_eq!(fs::read_to_string(root.join("src/main.act")).unwrap(), UNUSED_PROPAGATING);
    let text = stdout(&output);
    assert!(text.contains("review fixes left (not applied):"), "{text}");
    assert!(text.contains("E1120 src/main.act:6:5: replace the unused binding with `?`"), "{text}");
    assert!(text.contains("no fixes to apply"), "{text}");
}

const UNUSED_UNIT_VARIANT: &str = "verb main() {\n    erg none = Option[Int].None;\n}\n";

/// REQ-TYPE-0024, BUG-0155
#[test]
fn an_unused_binding_of_a_unit_variant_gets_no_drop_fix_because_drop_reads_a_call() {
    let root = project("unused-unit", UNUSED_UNIT_VARIANT);
    let diagnostic = first_diagnostic(&root);
    assert_eq!(diagnostic["code"], "E1120", "{diagnostic}");
    assert!(diagnostic["fixes"].as_array().is_none_or(|fixes| fixes.is_empty()), "{diagnostic}");
}
