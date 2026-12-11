//! The type written on a binding keeps the roles of its type arguments
//! (ADR-0046): `erg seen: Option[abs Page]` owns an `Option` that observes a
//! `Page`.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use std::process::Command;

use checked_runs::assert_prints;

const TYPES: &str = r#"
struct Page { count: Int, erg title: Buffer, }

verb page(erg count: Int) -> Page { return Page { count: count, title: Buffer[3], }; }
verb find(abs page: Page, erg wanted: Int) -> Option[abs Page] {
    if page.count == wanted { return Option[abs Page].Some(page); }
    return Option[abs Page].None;
}
"#;

/// What `actus check` writes to its error stream for a program whose `main`
/// has the statements `body`.
fn check_errors(label: &str, body: &str) -> String {
    let name = format!("actus-binding-roles-{label}-{}.act", std::process::id());
    let input = std::env::temp_dir().join(name);
    let source = format!("{TYPES}\nverb main() -> Int {{\n{body}\n    return 0;\n}}\n");
    std::fs::write(&input, source).expect("write the source");
    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .arg(&input)
        .output()
        .expect("start the check");
    let _ = std::fs::remove_file(&input);
    String::from_utf8_lossy(&check.stderr).into_owned()
}

/// BUG-0275, REQ-TYPE-0034
#[test]
fn a_binding_that_observes_takes_a_view() {
    let source = format!(
        "{TYPES}\nverb main() -> Int {{\n    erg held = page(count: 4);\n    \
         erg seen: Option[abs Page] = find(page: abs held, wanted: 4);\n    \
         println(int: case abs seen {{ Option.Some(page) => page.count, Option.None => 0, }});\n    \
         return 0;\n}}\n"
    );
    assert_prints("view", &source, "4");
}

/// BUG-0275, REQ-TYPE-0034
#[test]
fn a_binding_that_observes_does_not_take_an_owner() {
    let errors = check_errors(
        "owner",
        "    erg seen: Option[abs Page] = Option[Page].Some(page(count: 4));
    println(int: case abs seen { Option.Some(page) => page.count, Option.None => 0, });",
    );
    assert!(errors.contains("error[E1027]"), "{errors}");
    assert!(errors.contains("expected `Option[abs Page]`, found `Option[Page]`"), "{errors}");
}

/// BUG-0275, REQ-TYPE-0034, REQ-VIEW-0016
#[test]
fn a_binding_does_not_observe_a_scalar() {
    let errors = check_errors(
        "scalar",
        "    erg seen: Option[abs Int] = Option[Int].Some(4);
    println(int: case abs seen { Option.Some(n) => n, Option.None => 0, });",
    );
    assert!(errors.contains("error[E1147]"), "{errors}");
}

/// A view that a binding with a written type holds keeps its source frozen,
/// as it does without the type.
///
/// BUG-0275, REQ-TYPE-0034
#[test]
fn the_source_of_a_written_view_stays_frozen() {
    let errors = check_errors(
        "frozen",
        "    erg held = page(count: 4);
    erg seen: Option[abs Page] = find(page: abs held, wanted: 4);
    drop(held);
    println(int: case abs seen { Option.Some(page) => page.count, Option.None => 0, });",
    );
    assert!(errors.contains("error[E1009]"), "{errors}");
}

/// The message names the type of the value, also when the binding is written
/// with the type of a struct.
#[test]
fn a_binding_of_another_type_names_the_type_of_its_value() {
    let errors =
        check_errors("other", "    erg held = Option[Int].Some(4);\n    erg seen: Page = held;");
    assert!(errors.contains("expected `Page`, found `Option[Int]`"), "{errors}");
}
