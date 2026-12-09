//! `actus check` and `actus build` on structs and enums that do or do not hold a value of
//! their own type (E1044).
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The entry point every fixture ends with.
const MAIN: &str = "\"\"\"Entry point that returns 0.\"\"\"\nverb main() -> Int { return 0; }\n";

/// Writes `declarations` and the entry point to `fixture.act` in a fresh directory, runs
/// `actus check` on it there and returns the output.
fn check(label: &str, declarations: &str) -> Output {
    let root =
        std::env::temp_dir().join(format!("actus-recursive-types-{label}-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create fixture directory");
    fs::write(root.join("fixture.act"), format!("{declarations}\n{MAIN}")).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "fixture.act"])
        .current_dir(&root)
        .output()
        .expect("start actus");
    let _ = fs::remove_dir_all(root);
    output
}

/// A struct or an enum spelled like a parameter of `Result` or of a generic type it holds is
/// checked; the parameter is not taken for the type.
///
/// REQ-TYPE-0003, BUG-0232
#[test]
fn checks_a_type_spelled_like_a_type_parameter_of_a_type_it_holds() {
    for (label, declarations) in [
        ("struct-t", "struct T { erg r: Result[Int, Int], }"),
        ("enum-e", "enum E { V(Result[Int, Int]), W, }"),
        ("generic-s", "struct Box[S] { item: S, }\nstruct S { erg b: Box[Int], }"),
    ] {
        let output = check(label, declarations);
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout), "checked `fixture.act` successfully\n");
    }
}

/// A program whose struct is named like the parameter of the generic struct it holds is built
/// and runs.
///
/// REQ-TYPE-0003, BUG-0232
#[test]
fn builds_and_runs_a_struct_named_like_a_parameter_of_its_field_type() {
    let source = "struct Box[S] { item: S, }
struct S { erg b: Box[Int], }
\"\"\"Entry point that returns the item of the box a struct named S holds, 42.\"\"\"
verb main() -> Int {
    erg s = S { b: Box[Int] { item: 42, }, };
    return s.b.item;
}
";
    let root = std::env::temp_dir().join(format!("actus-recursive-types-run-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create fixture directory");
    fs::write(root.join("fixture.act"), source).expect("write fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "fixture.act", "--emit", "exe", "-o", "fixture.bin"])
        .current_dir(&root)
        .output()
        .expect("start actus");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let status = Command::new(root.join("fixture.bin")).status().expect("run the program");
    let _ = fs::remove_dir_all(root);
    assert_eq!(status.code(), Some(42));
}

/// Every run of `actus check` on a cycle of two types names the same type, at its declaration.
///
/// REQ-TYPE-0003, BUG-0232
#[test]
fn names_the_same_type_of_a_cycle_in_every_process() {
    let declarations = "struct Start { erg a: A, }\nstruct B { erg a: A, }\nstruct A { erg b: B, }";
    for run in 0..8 {
        let output = check("cycle", declarations);
        assert_eq!(output.status.code(), Some(1), "run {run}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "fixture.act: error[E1044] at 3:1: recursive type `A` requires indirection\n\
For more information about an error, run `actus explain E1044`.\n",
            "run {run}"
        );
    }
}

/// `actus check` rejects a struct or an enum that holds itself through `Option`, `Result`,
/// a generic struct or another type, and names the type at its declaration.
///
/// REQ-TYPE-0003, BUG-0231
#[test]
fn rejects_a_type_that_holds_itself_through_a_type_argument() {
    for (label, declarations, position, name) in [
        ("option", "struct S { erg o: Option[S], }", "1:1", "S"),
        ("result", "struct S {\n    erg r: Result[S, Int],\n}", "1:1", "S"),
        ("generic", "struct Box[T] { item: T, }\nstruct S { erg b: Box[S], }", "2:1", "S"),
        ("payload", "enum List { Cons(Option[List]), Nil, }", "1:1", "List"),
        ("mutual", "struct B { erg a: A, }\nstruct A { erg b: Option[B], }", "2:1", "A"),
    ] {
        let output = check(label, declarations);
        assert_eq!(output.status.code(), Some(1), "{label}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!(
                "fixture.act: error[E1044] at {position}: recursive type `{name}` requires \
indirection\nFor more information about an error, run `actus explain E1044`.\n"
            ),
            "{label}"
        );
    }
}

/// `actus check` accepts a struct that holds itself only through a view.
///
/// REQ-TYPE-0003, BUG-0231
#[test]
fn checks_a_type_that_holds_itself_only_through_a_view() {
    for (label, declarations) in [
        ("option-view", "struct Node { value: Int, next: Option[abs Node], }"),
        ("view-field", "struct Node { abs next: Option[Node], }"),
    ] {
        let output = check(label, declarations);
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// `actus check` rejects a struct or an enum that holds an array of itself, and accepts an
/// array of views of itself.
///
/// REQ-TYPE-0003
#[test]
fn rejects_a_type_that_holds_an_array_of_itself() {
    for (label, declarations, position, name) in [
        ("array", "struct S { erg a: Array[S, 2], }", "1:1", "S"),
        (
            "array-payload",
            "struct Item { id: Int, }\nenum List { Many(Array[List, 3]), Nil, }",
            "2:1",
            "List",
        ),
        ("array-in-option", "struct S {\n    erg o: Option[Array[S, 2]],\n}", "1:1", "S"),
    ] {
        let output = check(label, declarations);
        assert_eq!(output.status.code(), Some(1), "{label}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!(
                "fixture.act: error[E1044] at {position}: recursive type `{name}` requires \
indirection\nFor more information about an error, run `actus explain E1044`.\n"
            ),
            "{label}"
        );
    }
    let output = check("array-of-views", "struct S { erg a: Array[abs S, 2], }");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
