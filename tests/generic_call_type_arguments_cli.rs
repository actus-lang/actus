//! BUG-0241: a type written as a type argument of a generic call names a type
//! like a type written anywhere else. An unknown one is `E1023` at its own
//! spelling, at every depth, even when the verb never uses the parameter it
//! binds. The tests drive the CLI so the code and the position are the
//! contract.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, sources: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("actus-generic-call-arguments-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"generic-{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n"
        ),
    )
    .expect("write manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 4\nruntime = \"core\"\npackage = []\n")
        .expect("write lockfile");
    for (path, source) in sources {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, source).expect("write source");
    }
    root
}

fn check(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "src/main.act"])
        .current_dir(root)
        .output()
        .expect("run actus check")
}

/// `main.act` with a generic verb `pass[T]` that never uses `T`, called by
/// `main` with the type argument `argument` on line 4.
fn calling(argument: &str) -> String {
    format!("verb pass[T]() {{}}\n\nverb main() {{\n    pass[{argument}]();\n}}\n")
}

fn rejected(name: &str, sources: &[(&str, &str)]) -> String {
    let root = project(name, sources);
    let output = check(&root);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "the fixture was accepted");
    fs::remove_dir_all(root).expect("remove fixture");
    stderr
}

/// REQ-TYPE-0030, BUG-0241
#[test]
fn an_unknown_type_argument_of_a_generic_call_is_rejected_at_its_spelling() {
    let stderr = rejected("unknown", &[("main.act", &calling("Missing"))]);
    assert!(stderr.contains("src/main.act: error[E1023] at 4:10:"), "{stderr}");
    assert!(stderr.contains("unknown type `Missing`"), "{stderr}");
}

/// REQ-TYPE-0030, BUG-0241
#[test]
fn an_unknown_type_nested_in_a_type_argument_of_a_generic_call_is_rejected_at_its_spelling() {
    let stderr = rejected("nested", &[("main.act", &calling("Option[Missing]"))]);
    assert!(stderr.contains("src/main.act: error[E1023] at 4:17:"), "{stderr}");
}

/// REQ-TYPE-0030, BUG-0241
#[test]
fn an_unknown_type_two_levels_deep_in_a_generic_call_is_rejected_at_its_spelling() {
    let stderr = rejected("deep", &[("main.act", &calling("Result[Int, Option[Missing]]"))]);
    assert!(stderr.contains("src/main.act: error[E1023] at 4:29:"), "{stderr}");
}

/// REQ-TYPE-0030, BUG-0241
#[test]
fn a_private_type_named_through_its_module_in_a_generic_call_is_rejected() {
    let main = format!("import m;\n{}", calling("Option[m::Secret]"));
    let sources = [
        ("main.act", main.as_str()),
        ("m/m.act", "open f;\n"),
        ("m/f.act", "open verb f() -> Int { return 1; }\nenum Secret { Hidden, }\n"),
    ];
    let stderr = rejected("private", &sources);
    assert!(stderr.contains("src/main.act: error[E1109] at 5:17:"), "{stderr}");
    assert!(
        stderr.contains(
            "private declaration `Secret` from module `m` is not exported by facade `src/m/m.act`"
        ),
        "{stderr}"
    );
}

/// REQ-TYPE-0030, BUG-0241
#[test]
fn known_type_arguments_of_a_generic_call_stay_accepted() {
    let main = "verb pass[T]() {}\n\nverb sized[T, N: Usize]() {}\n\nverb forward[U]() {\n    pass[Option[U]]();\n}\n\nverb main() {\n    pass[Result[Int, Option[u8]]]();\n    sized[Int, 4]();\n    forward[Bool]();\n}\n";
    let root = project("known", &[("main.act", main)]);
    let output = check(&root);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    fs::remove_dir_all(root).expect("remove fixture");
}
