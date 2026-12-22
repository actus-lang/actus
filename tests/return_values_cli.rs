//! A `return` hands a value to the caller and names it (ADR-0152): what `actus check` says of
//! a `return` that names none and of a `return` in a verb that returns nothing, and how a verb
//! that returns nothing runs to the end of its body on every back end that is built in.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use std::fs;
use std::process::Command;

use checked_runs::{assert_prints, fixture_root};

/// What `actus check` writes to the error stream for `source`, which it rejects.
fn check_errors(label: &str, source: &str) -> String {
    let root = fixture_root(label, "check");
    fs::write(root.join("main.act"), source).expect("write the source");
    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "main.act"])
        .current_dir(&root)
        .output()
        .expect("start the check");
    let _ = fs::remove_dir_all(&root);
    assert!(!check.status.success(), "{label}: the program is accepted");
    String::from_utf8_lossy(&check.stderr).into_owned()
}

const NO_RETURN_HERE: &str = "error[E1172] at 6:9: this verb hands nothing to its caller, so it \
    has no `return`; it ends at the end of its body: remove the `return` and choose what runs \
    with `if` and `else`\n";

/// The fault is reported once, at the keyword, and says what to write, whether the verb
/// declares no result or `Void` and whether the `return` names a value or not.
///
/// BUG-0284, BUG-0286, REQ-OWN-0107, REQ-OWN-0106
#[test]
fn check_reports_a_return_in_a_verb_that_returns_nothing_at_the_keyword() {
    for (label, result, statement) in [
        ("bare", "", "return;"),
        ("void", " -> Void", "return;"),
        ("value", "", "return 3;"),
        ("case", "", "return case true { true => { note(); }, false => { }, };"),
    ] {
        let source = format!(
            "verb note() {{\n}}\n\nverb main(){result} {{\n    if true {{\n        {statement}\n    \
             }}\n    note();\n}}\n"
        );
        let errors = check_errors(label, &source);
        assert_eq!(errors.matches("error[").count(), 1, "{label}: {errors}");
        assert!(errors.starts_with(&format!("main.act: {NO_RETURN_HERE}")), "{label}: {errors}");
        assert!(errors.contains("run `actus explain E1172`"), "{label}: {errors}");
    }
}

/// BUG-0283, REQ-OWN-0108
#[test]
fn check_reports_a_return_without_a_value_and_says_what_to_write() {
    let errors = check_errors("valueless", "verb main() -> Int {\n    return;\n}\n");
    assert_eq!(errors.matches("error[").count(), 1, "{errors}");
    let expected = "main.act: error[E1028] at 2:5: `return` without a value; write the value this \
                    verb hands to its caller, as in `return <expression>;`\n";
    assert!(errors.starts_with(expected), "{errors}");
}

/// A verb that returns nothing, with no result written or with `Void`, has no `return`: it
/// runs to the end of its body on the path that an `if`, a `case` or a loop chooses, and
/// releases there what it still owns.
///
/// REQ-OWN-0106, REQ-OWN-0107
#[test]
fn a_verb_that_returns_nothing_runs_to_the_end_of_its_body_on_every_path() {
    let source = "\
verb note(erg n: Int) { println(int: n); }
verb quiet(erg flag: Bool) -> Void { if flag { note(n: 1); } else { note(n: 2); } }
verb walk() { for erg i in 0..3 { if i == 1 { note(n: 10 + i); } } loop { break; } }
verb choose(erg flag: Bool) { case flag { true => { note(n: 3); }, false => { note(n: 4); }, }; }
verb keep(dat held: Buffer, erg flag: Bool) { if flag { note(n: 5); } }
verb main() -> Int {
    quiet(flag: true);
    quiet(flag: false);
    walk();
    choose(flag: false);
    erg first: Buffer = Buffer[8];
    keep(held: dat first, flag: true);
    erg second: Buffer = Buffer[8];
    keep(held: dat second, flag: false);
    return 0;
}
";
    assert_prints("ends-at-its-body", source, "1 2 11 4 5");
}
