//! ADR-0153, REQ-OWN-0117: strict mode rejects the short form of a conditional, in which an
//! owner is handed over or released on one path and still held where another path ends, with
//! `E1820` in `check` and in `build`, in every production source file of the package. The
//! explicit form passes, and without `--strict` the short form is accepted.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const SEND: &str = "\"\"\"Receive `packet` as its owner and release it where the verb ends.\"\"\"\nverb send(dat packet: Buffer) {}\n";
const ENTRY: &str = "\"\"\"Entry point of the strict release fixture; it returns the exit status 0.\"\"\"\nverb main() -> Int { return 0; }\n";
const ROUTE_DOC: &str = "\"\"\"Receive `packet` as its owner and hand it to `send` when `urgent` is true; no path keeps it.\"\"\"\n";

/// The process id and a counter unique in this test process, so that tests running in parallel
/// never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-strict-release-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"strict-release\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 4\nruntime = \"core\"\npackage = []\n")
        .expect("write lockfile");
    for (path, source) in files {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("source parent")).expect("create directory");
        fs::write(path, source).expect("write source");
    }
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// A project whose entry file holds `route` with `body`.
fn routed(name: &str, body: &str) -> PathBuf {
    let route =
        format!("{ROUTE_DOC}verb route(dat packet: Buffer, erg urgent: Bool) {{\n{body}\n}}\n");
    project(name, &[("main.act", &format!("{SEND}{route}{ENTRY}"))])
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).replace('\\', "/")
}

const SHORT_IF: &str = "    if urgent {\n        send(packet: dat packet);\n    }";
const EXPLICIT_IF: &str = "    if urgent {\n        send(packet: dat packet);\n    } else {\n        drop(packet);\n    }";

/// REQ-OWN-0117
#[test]
fn strict_check_rejects_the_short_form_and_says_what_to_write() {
    let root = routed("short-if", SHORT_IF);
    let standard = actus(&root, &["check", "src/main.act"]);
    assert!(standard.status.success(), "stderr: {}", stderr_of(&standard));
    let strict = actus(&root, &["check", "--strict", "src/main.act"]);
    let stderr = stderr_of(&strict);
    assert_eq!(strict.status.code(), Some(1), "stderr: {stderr}");
    assert_eq!(
        stderr.lines().next().unwrap_or_default(),
        "src/main.act: error[E1820] at 5:5: strict mode: `packet` is handed over or released on \
         one path of an `if` and still held on the path that skips the block of this `if`; add \
         `else { drop(packet); }` to this `if`",
        "stderr: {stderr}"
    );
    assert_eq!(stderr.matches("error[").count(), 1, "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-OWN-0117, REQ-OWN-0110
#[test]
fn strict_check_accepts_the_explicit_form() {
    let root = routed("explicit-if", EXPLICIT_IF);
    let strict = actus(&root, &["check", "--strict", "src/main.act"]);
    assert!(strict.status.success(), "stderr: {}", stderr_of(&strict));
    let _ = fs::remove_dir_all(root);
}

/// The errors of `actus check --strict` for `route` with `body`, without the name of the file.
fn strict_errors(name: &str, body: &str) -> Vec<String> {
    let root = routed(name, body);
    let strict = actus(&root, &["check", "--strict", "src/main.act"]);
    let stderr = stderr_of(&strict);
    let _ = fs::remove_dir_all(root);
    let errors = stderr.lines().filter_map(|line| line.strip_prefix("src/main.act: error"));
    errors.map(str::to_owned).collect()
}

/// The error points at the arm of a `case` and at the block of an `if` that
/// still holds the owner, and says what to write there.
/// REQ-OWN-0117
#[test]
fn strict_check_names_the_arm_that_still_holds_the_owner() {
    let case = "    case urgent {\n        true => {\n            send(packet: dat packet);\n        },\n        false => {\n        },\n    };";
    let block = "    if urgent {\n    } else {\n        send(packet: dat packet);\n    }";
    for (name, body, place) in [
        (
            "case-arm",
            case,
            "[E1820] at 9:18: strict mode: `packet` is handed over or released on one path of a `case` and still held where this block ends; write `drop(packet);` at the end of the block",
        ),
        (
            "then-block",
            block,
            "[E1820] at 5:15: strict mode: `packet` is handed over or released on one path of an `if` and still held where this block ends; write `drop(packet);` at the end of the block",
        ),
    ] {
        assert_eq!(strict_errors(name, body), [place], "{body}");
    }
}

/// An `else if` chain gets one error for each of its blocks that still
/// holds the owner and one for the `else` that it lacks; the program in which each
/// was followed passes.
/// REQ-OWN-0117
#[test]
fn strict_check_reports_every_path_of_an_else_if_chain() {
    let chain = "    if urgent {\n        send(packet: dat packet);\n    } else if packet[0] == 2u8 {\n        println(int: 20);\n    } else if packet[0] == 3u8 {\n        println(int: 30);\n    }";
    let held =
        "strict mode: `packet` is handed over or released on one path of an `if` and still held";
    assert_eq!(
        strict_errors("chain", chain),
        [
            format!(
                "[E1820] at 7:32: {held} where this block ends; write `drop(packet);` at the end of the block"
            ),
            format!(
                "[E1820] at 9:12: {held} on the path that skips the block of this `if`; add `else {{ drop(packet); }}` to this `if`"
            ),
            format!(
                "[E1820] at 9:32: {held} where this block ends; write `drop(packet);` at the end of the block"
            ),
        ]
    );
    let followed = "    if urgent {\n        send(packet: dat packet);\n    } else if packet[0] == 2u8 {\n        println(int: 20);\n        drop(packet);\n    } else if packet[0] == 3u8 {\n        println(int: 30);\n        drop(packet);\n    } else {\n        drop(packet);\n    }";
    assert_eq!(strict_errors("chain-followed", followed), [] as [&str; 0]);
    // Following one of the three leaves the two others.
    let partly = "    if urgent {\n        send(packet: dat packet);\n    } else if packet[0] == 2u8 {\n        println(int: 20);\n    } else if packet[0] == 3u8 {\n        println(int: 30);\n    } else {\n        drop(packet);\n    }";
    let errors = strict_errors("chain-partly", partly);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].starts_with("[E1820] at 7:32: "), "{errors:?}");
    assert!(errors[1].starts_with("[E1820] at 9:32: "), "{errors:?}");
}

/// The error says where the statement stands when the path ends in a value,
/// and how to write an arm of a `case` that is one expression.
/// REQ-OWN-0117, REQ-OWN-0111
#[test]
fn strict_check_says_where_the_release_stands_beside_a_value() {
    let held = "strict mode: `packet` is handed over or released on one path of";
    let value_if = "    erg sent = if urgent {\n        send(packet: dat packet);\n        1\n    } else {\n        2\n    };\n    println(int: sent);";
    let value_arm = "    erg sent = case urgent {\n        true => {\n            send(packet: dat packet);\n            1;\n        },\n        false => 2,\n    };\n    println(int: sent);";
    let statement_arm = "    case urgent {\n        true => send(packet: dat packet),\n        false => println(int: 2),\n    };";
    for (name, body, error) in [
        (
            "value-if",
            value_if,
            format!(
                "[E1820] at 8:12: {held} an `if` and still held where this block ends; write `drop(packet);` directly before the value that the block ends in"
            ),
        ),
        (
            "value-arm",
            value_arm,
            format!(
                "[E1820] at 10:18: {held} a `case` and still held where this arm ends; write the arm as a block with `drop(packet);` directly before its value"
            ),
        ),
        (
            "statement-arm",
            statement_arm,
            format!(
                "[E1820] at 7:18: {held} a `case` and still held where this arm ends; write the arm as a block that ends with `drop(packet);`"
            ),
        ),
    ] {
        assert_eq!(strict_errors(name, body), [error], "{body}");
    }
}

/// REQ-OWN-0117
#[test]
fn strict_build_rejects_the_short_form_and_writes_no_artifact() {
    let root = routed("build", SHORT_IF);
    let standard = actus(&root, &["build", "--emit", "obj", "-o", "standard.o"]);
    assert!(standard.status.success(), "stderr: {}", stderr_of(&standard));
    assert!(root.join("standard.o").exists());
    let strict = actus(&root, &["build", "--strict", "--emit", "obj", "-o", "strict.o"]);
    let stderr = stderr_of(&strict);
    assert_eq!(strict.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("src/main.act: error[E1820] at 5:5: strict mode: `packet`"),
        "{stderr}"
    );
    assert!(!root.join("strict.o").exists());
    let explicit = routed("build-explicit", EXPLICIT_IF);
    let strict = actus(&explicit, &["build", "--strict", "--emit", "obj", "-o", "strict.o"]);
    assert!(strict.status.success(), "stderr: {}", stderr_of(&strict));
    assert!(explicit.join("strict.o").exists());
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(explicit);
}

/// The files of a module are checked, not only the entry file.
/// REQ-OWN-0117
#[test]
fn strict_check_reports_the_short_form_in_a_module_file() {
    let route = format!(
        "{ROUTE_DOC}open verb route(dat packet: Buffer, erg urgent: Bool) {{\n{SHORT_IF}\n}}\n"
    );
    let root = project(
        "module",
        &[
            ("main.act", &format!("import {{ open routes }};\n{ENTRY}")),
            (
                "routes/routes.act",
                "\"\"\"Re-export the routing verb of the routes module.\"\"\"\nopen route;\n",
            ),
            ("routes/route.act", &format!("{SEND}{route}")),
        ],
    );
    let strict = actus(&root, &["check", "--strict", "src/main.act"]);
    let stderr = stderr_of(&strict);
    assert_eq!(strict.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("src/routes/route.act: error[E1820] at 5:5: strict mode: `packet`"),
        "stderr: {stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

/// A test run measures the files that a check measures: the short form of a verb is reported
/// before a test runs, and the explicit form passes.
/// REQ-OWN-0117
#[test]
fn strict_test_run_reports_the_short_form_of_the_package() {
    let strict_test = |name: &str, body: &str| {
        let root = routed(name, body);
        fs::create_dir_all(root.join("tests")).expect("create the project tests");
        let test = "\"\"\"The project has one test, which holds.\"\"\"\n\
            meta test verb holds() -> Int { return 0; }\n";
        fs::write(root.join("tests/holds.act"), test).expect("write the test");
        let standard = actus(&root, &["test"]);
        assert!(standard.status.success(), "{name}: {}", stderr_of(&standard));
        let strict = actus(&root, &["test", "--strict"]);
        let _ = fs::remove_dir_all(root);
        (strict.status.code(), stderr_of(&strict))
    };
    let (status, stderr) = strict_test("test-short", SHORT_IF);
    assert_eq!(status, Some(1), "stderr: {stderr}");
    let error = "src/main.act: error[E1820] at 5:5: strict mode: `packet` is handed over";
    assert!(stderr.contains(error), "stderr: {stderr}");
    let (status, stderr) = strict_test("test-explicit", EXPLICIT_IF);
    assert_eq!(status, Some(0), "stderr: {stderr}");
}
