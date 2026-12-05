//! A struct, enum or pack is never duplicated implicitly, whichever way its
//! name is written (REQ-COPY-0008, BUG-0189): `errs::Failure` and `Failure` name
//! one type, so storing a payload that an `abs` view holds into a new value is
//! rejected for both spellings, and a written `copy` of a `meta copy` type is
//! accepted for both.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

const ERRORS: &str = "\"\"\"Failure of the fixture: no payload, not a copy type.\"\"\"\n\
open enum Failure {\n    \"\"\"Down.\"\"\"\n    Down,\n    \"\"\"Up.\"\"\"\n    Up,\n}\n\n\
\"\"\"Failure of the fixture that a caller may duplicate.\"\"\"\n\
meta copy\nopen enum Marked {\n    \"\"\"Down.\"\"\"\n    Down,\n    \"\"\"Up.\"\"\"\n    Up,\n}\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project whose module `errs` exports `Failure` and `Marked`, and whose
/// `main.act` opens `errs` or not, as `import_line` says.
fn project(import_line: &str, verb: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-qualified-copy-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let main = format!(
        "{import_line}\n\n{verb}\n\n\"\"\"Entry.\"\"\"\nverb main() -> Int {{ return 0; }}\n"
    );
    for (path, content) in [
        ("Actus.toml", MANIFEST.to_owned()),
        ("src/main.act", main),
        ("src/errs/errs.act", "\"\"\"Facade.\"\"\"\nopen kinds;\n".to_owned()),
        ("src/errs/kinds.act", ERRORS.to_owned()),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn check(root: &Path) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "--strict"])
        .current_dir(root)
        .output()
        .expect("run actus");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

/// A verb that repeats the error of a result that an `abs` view holds. `ty` is
/// the error type as written and `err` the argument of the new `Err`.
fn repeat(ty: &str, err: &str) -> String {
    format!(
        "\"\"\"Repeats the error of a result held through a view.\"\"\"\n\
         verb pass(abs flushed: Result[Int, {ty}]) -> Result[Int, {ty}] {{\n    \
         return case flushed {{\n        \
         Result.Err(error) => Result[Int, {ty}].Err({err}),\n        \
         Result.Ok(count) => Result[Int, {ty}].Ok(count),\n    }};\n}}"
    )
}

/// REQ-COPY-0008, BUG-0189
#[test]
fn an_error_taken_from_a_view_is_not_copied_implicitly_whether_or_not_it_is_qualified() {
    for (import_line, ty) in
        [("import { open errs };", "Failure"), ("import errs;", "errs::Failure")]
    {
        let root = project(import_line, &repeat(ty, "error"));
        let (success, stderr) = check(&root);
        assert!(!success, "`{ty}` was copied implicitly: {stderr}");
        assert!(stderr.contains("E1019"), "`{ty}`: {stderr}");
        let _ = fs::remove_dir_all(root);
    }
}

/// REQ-COPY-0008, REQ-COPY-0012, BUG-0189
#[test]
fn a_written_copy_of_a_copy_type_is_accepted_whether_or_not_it_is_qualified() {
    for (import_line, ty) in [("import { open errs };", "Marked"), ("import errs;", "errs::Marked")]
    {
        let root = project(import_line, &repeat(ty, "copy(value: abs error)"));
        let (success, stderr) = check(&root);
        assert!(success, "`{ty}`: {stderr}");
        let _ = fs::remove_dir_all(root);
    }
}

/// REQ-COPY-0008, BUG-0189
#[test]
fn a_written_copy_of_a_type_that_is_not_a_copy_type_is_rejected() {
    let root = project("import { open errs };", &repeat("Failure", "copy(value: abs error)"));
    let (success, stderr) = check(&root);
    assert!(!success, "{stderr}");
    let _ = fs::remove_dir_all(root);
}
