//! BUG-0247: a private type of an imported module written through the
//! importer's namespace, `m::Secret`, is reported as private (E1109) in every
//! type position, with the message of the unqualified spelling `Secret`,
//! instead of as an unknown type (E1023).
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Module `m` exports `f` and `Public`, and keeps the enum `Secret`, the
/// struct `Hush` and the role `Quiet` private.
const MODULE: &str = "open verb f() -> Int { return 1; }\nenum Secret { Hidden, }\n\
struct Hush { a: Int, }\nrole Quiet { verb q(abs self: Self) -> Int; }\nopen enum Public { Shown, }\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, main: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-private-type-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src/m")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"private-type\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 4\nruntime = \"core\"\npackage = []\n")
        .expect("write lockfile");
    fs::write(root.join("src/main.act"), main).expect("write main");
    fs::write(root.join("src/m/m.act"), "open f;\n").expect("write facade");
    fs::write(root.join("src/m/f.act"), MODULE).expect("write module");
    root
}

fn check(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "src/main.act"])
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// The first diagnostic line of `actus check`, which must fail.
fn first_error(label: &str, main: &str) -> String {
    let root = project(label, main);
    let output = check(&root);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    fs::remove_dir_all(&root).expect("remove fixture");
    assert!(!output.status.success(), "{label}: the fixture was accepted");
    stderr.lines().next().unwrap_or_default().to_owned()
}

/// The text of a diagnostic line after its location.
fn message(line: &str) -> &str {
    line.split_once(": ").and_then(|(_, rest)| rest.split_once(": ")).map_or(line, |(_, text)| text)
}

fn private(name: &str) -> String {
    format!(
        "private declaration `{name}` from module `m` is not exported by facade `src/m/m.act`; \
         help: mark `{name}` as `open` in its module to export it"
    )
}

/// Each type position: its label, the source of `main.act`, the private
/// declaration and the location of the qualified spelling.
const POSITIONS: &[(&str, &str, &str, &str)] = &[
    ("declared-type", "import m;\nverb main() { erg x: m::Secret = 1; }\n", "Secret", "2:15"),
    ("parameter", "import m;\nverb g(abs s: m::Secret) {}\nverb main() {}\n", "Secret", "2:15"),
    (
        "return-type-argument",
        "import m;\nverb g() -> Option[m::Secret] { return Option[Int].None; }\nverb main() {}\n",
        "Secret",
        "2:20",
    ),
    (
        "generic-call-argument",
        "import m;\nverb pass[T]() {}\nverb main() { pass[Option[m::Secret]](); }\n",
        "Secret",
        "3:27",
    ),
    ("cast", "import m;\nverb main() { erg x: Int = 1 as m::Secret; }\n", "Secret", "2:28"),
    (
        "constructor-target",
        "import m;\nverb main() { erg x = Option[m::Secret].None; drop(x); }\n",
        "Secret",
        "2:30",
    ),
    (
        "dotted-call-target",
        "import m;\nverb main() { erg x = Result[Int, m::Secret].Ok(1); drop(x); }\n",
        "Secret",
        "2:35",
    ),
    ("field", "import m;\nstruct S { s: m::Secret, }\nverb main() {}\n", "Secret", "2:15"),
    ("payload", "import m;\nenum E { A(m::Secret), }\nverb main() {}\n", "Secret", "2:12"),
    (
        "struct-literal",
        "import m;\nverb main() { erg h = m::Hush { a: 1, }; drop(h); }\n",
        "Hush",
        "2:23",
    ),
    (
        "pattern",
        "import m;\nverb k(abs p: m::Public) -> Int { return case p { m::Secret.Hidden => 1, _ => 0, }; }\nverb main() {}\n",
        "Secret",
        "2:51",
    ),
    (
        "generic-bound",
        "import m;\nverb b[T: m::Quiet](abs t: T) {}\nverb main() {}\n",
        "Quiet",
        "2:11",
    ),
    (
        "perform",
        "import m;\nstruct W { a: Int, }\nperform m::Quiet for W { verb q(abs self: W) -> Int { return 1; } }\nverb main() {}\n",
        "Quiet",
        "3:1",
    ),
];

/// REQ-MOD-0020, BUG-0247
#[test]
fn a_qualified_private_type_is_private_in_every_type_position() {
    for (label, main, name, location) in POSITIONS {
        let line = first_error(label, main);
        let expected = format!("src/main.act: error[E1109] at {location}: {}", private(name));
        assert_eq!(line, expected, "{label}");
    }
}

/// REQ-MOD-0020, BUG-0247
#[test]
fn a_qualified_private_type_has_the_message_of_the_unqualified_spelling() {
    // The type arguments of a constructor target are checked only through the
    // namespace: there an unqualified name may be the importer's own type.
    for (label, main, _, _) in POSITIONS.iter().filter(|(label, ..)| !label.ends_with("-target")) {
        let qualified = first_error(label, main);
        let unqualified = first_error(
            label,
            &main
                .replace("m::Secret", "Secret")
                .replace("m::Hush", "Hush")
                .replace("m::Quiet", "Quiet"),
        );
        assert!(unqualified.contains("error[E1109]"), "{label}: {unqualified}");
        assert_eq!(message(&qualified), message(&unqualified), "{label}");
    }
}

/// The namespace of an aliased import is stripped the same way.
/// REQ-MOD-0020, BUG-0247
#[test]
fn a_private_type_behind_an_import_alias_is_private() {
    let line = first_error("alias", "import m as q;\nverb main() { erg x: q::Secret = 1; }\n");
    assert_eq!(line, format!("src/main.act: error[E1109] at 2:15: {}", private("Secret")));
}

/// Only the importer's own namespace is stripped: `other::Secret` names no
/// imported module and stays an unknown type.
/// REQ-MOD-0020, BUG-0247
#[test]
fn a_private_name_behind_an_unrelated_qualifier_is_still_unknown() {
    let line = first_error("other", "import m;\nverb main() { erg x: other::Secret = 1; }\n");
    assert_eq!(line, "src/main.act: error[E1023] at 2:22: unknown type `Secret`");
}

/// The importer's own type of the name of a private type of `m`, written
/// unqualified as a type argument of a constructor target, stays accepted.
/// REQ-MOD-0020, BUG-0247
#[test]
fn an_own_type_named_like_a_private_one_stays_accepted_in_a_constructor_target() {
    let main = "import m;\nenum Secret { Mine, }\nverb main() {\n    erg y = Option[Secret].None;\n    \
                drop(y);\n    erg z = Result[Int, Secret].Ok(1);\n    drop(z);\n}\n";
    let root = project("own", main);
    let output = check(&root);
    fs::remove_dir_all(&root).expect("remove fixture");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-MOD-0020, BUG-0247
#[test]
fn a_qualified_open_type_stays_accepted() {
    let main = "import m;\nverb main() {\n    erg x: m::Public = m::Public.Shown;\n    drop(x);\n    \
                erg y = Option[m::Public].None;\n    drop(y);\n}\n";
    let root = project("open", main);
    let output = check(&root);
    fs::remove_dir_all(&root).expect("remove fixture");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
