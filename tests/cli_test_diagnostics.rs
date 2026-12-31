//! BUG-0185: `actus test` printed the diagnostic of a test file that does not
//! check behind a second `error:` (`error: ./tests/x.act: error[E1069] ...`).
//! It prints the diagnostic once, in the form `actus check` prints it.
//! REQ-MOD-0032: it judges the program of a test as the plan that builds it.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A project named `report` with one `numbers` module and `files` written
/// relative to the project root.
fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-test-diagnostics-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let base = [
        ("Actus.toml", "[package]\nname = \"report\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n"),
        ("src/main.act", "import { open numbers };\nverb main() -> Int { return one() - 1; }\n"),
        ("src/numbers/numbers.act", "open one;\n"),
        ("src/numbers/one.act", "open verb one() -> Int { return 1; }\n"),
    ];
    for (path, source) in base.iter().chain(files) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, source).expect("write fixture file");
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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// REQ-CLI-0031, BUG-0185
#[test]
fn a_test_file_that_does_not_check_is_reported_as_check_reports_it() {
    let root = project(
        "unknown-verb",
        &[("tests/x.act", "meta test\nverb broken() -> Int {\n    return nosuch(value: 1);\n}\n")],
    );
    let test = actus(&root, &["test"]);
    let check = actus(&root, &["check", "./tests/x.act"]);
    let (test_report, check_report) = (stderr(&test), stderr(&check));
    assert_eq!(test.status.code(), Some(1), "{test_report}");
    assert_eq!(check.status.code(), Some(1), "{check_report}");
    let diagnostic = check_report.lines().next().expect("check prints the diagnostic");
    assert!(diagnostic.contains("error[E1069]"), "{check_report}");
    assert_eq!(test_report.lines().next(), Some(diagnostic), "{test_report}");
    assert!(!test_report.contains("error: "), "{test_report}");
    assert!(test_report.contains("run `actus explain E1069`"), "{test_report}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0031, BUG-0185
#[test]
fn a_module_test_that_does_not_load_is_reported_without_a_prefix() {
    let root = project(
        "module-load",
        &[(
            "src/numbers/tests/dup.act",
            "verb one() -> Int { return 2; }\nmeta test\nverb two() -> Int { return one() - 2; }\n",
        )],
    );
    let output = actus(&root, &["test"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    let first = report.lines().next().unwrap_or_default();
    assert!(first.starts_with("./src/numbers/") && first.contains(": error[E1106]"), "{report}");
    assert!(!report.contains("cannot load module"), "{report}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLI-0031, BUG-0185
#[test]
fn a_test_layout_error_is_reported_without_a_prefix() {
    let root = project(
        "layout",
        &[("tests/nested/z.act", "meta test\nverb nested() -> Int { return 0; }\n")],
    );
    let output = actus(&root, &["test"]);
    let report = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert!(report.starts_with("./tests/nested/z.act: error[E1143]"), "{report}");
    let _ = fs::remove_dir_all(root);
}

/// A pack, its serialization contract, and a verb that asks for the size of one encoded frame.
const FRAME: &str = "pack Reading {
    erg storage: Array[u8, 8];
    layout little;
    fields {
        erg low: u32 at 0;
        erg high: u32 at 32;
    }
}
serialize Frame from Reading {
    layout little;
    version u16 at 0;
    payload bytes at 2 length 1;
    checksum crc32 over 0 .. 3 at 3;
}
verb encoded_size() -> Int {
    erg reading = Reading { storage: Array[u8, 8](), };
    erg output = Buffer[0];
    erg encoded = frame_encode(value: abs reading, output: ins output);
    return case dat encoded {
        Result.Ok(count) => if count == 8u32 { 8 } else { 1 },
        Result.Err(_) => 2,
    };
}
";

/// REQ-MOD-0032
#[test]
fn a_test_calls_the_verbs_of_a_serialization_contract() {
    let test = "meta test\nverb encodes() -> Int { return encoded_size() - 8; }\n";
    let own = format!("{FRAME}{test}");
    let programs: [&[(&str, &str)]; 3] = [
        &[("tests/frame.act", &own)],
        &[("src/numbers/tests/frame.act", &own)],
        &[("src/numbers/frame.act", FRAME), ("src/numbers/tests/frame.act", test)],
    ];
    for files in programs {
        let root = project("serialize", files);
        let output = actus(&root, &["test"]);
        let report = String::from_utf8_lossy(&output.stdout).into_owned();
        assert_eq!(output.status.code(), Some(0), "{files:?}: {report}{}", stderr(&output));
        assert!(report.contains("1 passed; 0 failed"), "{files:?}: {report}");
        let _ = fs::remove_dir_all(root);
    }
}

/// REQ-MOD-0032
#[test]
fn a_fault_that_a_constant_makes_is_reported_once_as_check_reports_it() {
    let root = project(
        "constant-index",
        &[(
            "tests/x.act",
            "const LAST: Int = 9;\nmeta test\nverb reads() -> Int {\n    erg bytes = Array[u8, 4]();\n    \
             erg last = bytes[LAST];\n    return 0;\n}\n",
        )],
    );
    let check = stderr(&actus(&root, &["check", "./tests/x.act"]));
    assert!(check.starts_with("./tests/x.act: error[E1085] at 5:22"), "{check}");
    for arguments in [&["test"][..], &["test", "--list"]] {
        let output = actus(&root, arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}: {}", stderr(&output));
        assert_eq!(stderr(&output), check, "{arguments:?}");
    }
    let _ = fs::remove_dir_all(root);
}
