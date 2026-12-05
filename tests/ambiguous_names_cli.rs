//! An unqualified name that two modules offer is reported at the use and names
//! both modules (REQ-MOD-0007, ADR-0141). Two modules that declare an identical
//! constant are the program that reaches this check while ADR-0141 step 2 is
//! under way; the same check covers verbs once they may coexist.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
const LIMIT: &str =
    "\"\"\"Frame limit written identically in two modules.\"\"\"\nopen const LIMIT: Int = 10;\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Modules `left` and `right` that each declare `LIMIT`, plus `extra` files.
fn project(files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-ambiguous-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let mut all = vec![("Actus.toml", MANIFEST)];
    for module in ["left", "right"] {
        all.push((
            if module == "left" { "src/left/left.act" } else { "src/right/right.act" },
            "\"\"\"Facade.\"\"\"\nopen limit;\n",
        ));
        all.push((
            if module == "left" { "src/left/limit.act" } else { "src/right/limit.act" },
            LIMIT,
        ));
    }
    all.extend_from_slice(files);
    for (path, content) in all {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn check_strict(root: &Path) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "--strict"])
        .current_dir(root)
        .output()
        .expect("run actus check");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

fn rejected(files: &[(&str, &str)]) -> String {
    let root = project(files);
    let (success, stderr) = check_strict(&root);
    assert!(!success, "the program must not check: {stderr}");
    let _ = fs::remove_dir_all(root);
    stderr
}

fn accepted(files: &[(&str, &str)]) {
    let root = project(files);
    let (success, stderr) = check_strict(&root);
    assert!(success, "the program must check: {stderr}");
    let _ = fs::remove_dir_all(root);
}

const OPEN_BOTH: &str = "import { open left, open right };\n\n\"\"\"Uses LIMIT unqualified.\"\"\"\nverb main() -> Int {\n    return LIMIT;\n}\n";

/// REQ-MOD-0007
#[test]
fn two_opened_modules_make_an_unqualified_name_ambiguous_in_the_program() {
    let stderr = rejected(&[("src/main.act", OPEN_BOTH)]);
    assert!(stderr.contains("error[E1155]"), "{stderr}");
    assert!(stderr.contains("`LIMIT` is ambiguous in the program"), "{stderr}");
    assert!(stderr.contains("`left` and `right`"), "{stderr}");
    assert!(stderr.contains("`left::LIMIT` or `right::LIMIT`"), "{stderr}");
}

/// REQ-MOD-0007
#[test]
fn a_selecting_import_of_the_name_from_both_modules_is_ambiguous() {
    let main = "import { left { LIMIT }, right { LIMIT } };\n\n\"\"\"Uses LIMIT.\"\"\"\nverb main() -> Int {\n    return LIMIT;\n}\n";
    let stderr = rejected(&[("src/main.act", main)]);
    assert!(stderr.contains("error[E1155]"), "{stderr}");
}

/// REQ-MOD-0007
#[test]
fn the_programs_own_declaration_does_not_hide_an_opened_one() {
    let main = format!(
        "import {{ open left }};\n\n{LIMIT}\n\"\"\"Uses LIMIT.\"\"\"\nverb main() -> Int {{\n    return LIMIT;\n}}\n"
    );
    let stderr = rejected(&[("src/main.act", &main)]);
    assert!(stderr.contains("error[E1155]"), "{stderr}");
    assert!(stderr.contains("the program"), "{stderr}");
    assert!(stderr.contains("`left`"), "{stderr}");
}

/// REQ-MOD-0007
#[test]
fn a_module_of_the_program_reports_the_same_ambiguity() {
    let user = "import { open left, open right };\n\n\"\"\"Reads LIMIT.\"\"\"\nopen verb read() -> Int {\n    return LIMIT;\n}\n";
    let main =
        "import app;\n\n\"\"\"Entry.\"\"\"\nverb main() -> Int {\n    return app::read();\n}\n";
    let stderr = rejected(&[
        ("src/app/app.act", "\"\"\"Facade.\"\"\"\nopen user;\n"),
        ("src/app/user.act", user),
        ("src/main.act", main),
    ]);
    assert!(stderr.contains("error[E1155]"), "{stderr}");
    assert!(stderr.contains("in module `app`"), "{stderr}");
}

/// REQ-MOD-0007
#[test]
fn qualified_names_and_a_single_opened_module_stay_valid() {
    let qualified = "import { left, right };\n\n\"\"\"Qualified.\"\"\"\nverb main() -> Int {\n    return left::LIMIT + right::LIMIT;\n}\n";
    accepted(&[("src/main.act", qualified)]);
    let one_open = "import { open left, right };\n\n\"\"\"One opened.\"\"\"\nverb main() -> Int {\n    return LIMIT + right::LIMIT;\n}\n";
    accepted(&[("src/main.act", one_open)]);
}
