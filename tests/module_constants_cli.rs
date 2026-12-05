//! Constants of one name in two modules are two constants (REQ-MOD-0010,
//! ADR-0141): a qualified use names one, the initializer of an imported constant
//! names the constants of its own module, and an unqualified use that both can
//! answer is `E1155`.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project with `Actus.toml`, `src/main.act` and the module files `left` and
/// `right`, each a facade `open limits;` and a `limits.act` with `body`.
fn project(main: &str, left: &str, right: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-constants-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let mut files = vec![("Actus.toml".to_owned(), MANIFEST.to_owned())];
    files.push(("src/main.act".to_owned(), main.to_owned()));
    for (module, body) in [("left", left), ("right", right)] {
        files.push((
            format!("src/{module}/{module}.act"),
            "\"\"\"Facade.\"\"\"\nopen limits;\n".to_owned(),
        ));
        files.push((format!("src/{module}/limits.act"), body.to_owned()));
    }
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn actus(root: &Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn backends() -> Vec<&'static str> {
    let mut backends = Vec::new();
    if cfg!(feature = "llvm") {
        backends.push("llvm");
    }
    if cfg!(feature = "cranelift") {
        backends.push("cranelift");
    }
    backends
}

/// Checks the project and runs it on every backend; returns the exit status.
fn run_everywhere(root: &Path) -> i32 {
    let check = actus(root, &["check", "--strict"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    let statuses = backends()
        .into_iter()
        .map(|backend| {
            actus(root, &["run", "--backend", backend]).status.code().expect("the program exits")
        })
        .collect::<Vec<_>>();
    assert!(statuses.windows(2).all(|pair| pair[0] == pair[1]), "backends disagree: {statuses:?}");
    statuses[0]
}

const TEN: &str = "\"\"\"Frame limit of the left module.\"\"\"\nopen const LIMIT: Int = 10;\n";
const TWENTY: &str = "\"\"\"Frame limit of the right module.\"\"\"\nopen const LIMIT: Int = 20;\n";

/// REQ-MOD-0010
#[test]
fn constants_of_one_name_in_two_modules_are_two_constants() {
    let main = "import left;\nimport right;\n\n\"\"\"Adds both limits.\"\"\"\nverb main() -> Int {\n    return left::LIMIT + right::LIMIT;\n}\n";
    let root = project(main, TEN, TWENTY);
    assert_eq!(run_everywhere(&root), 30);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0010
#[test]
fn an_initializer_names_the_constants_of_its_own_module() {
    let left = "\"\"\"Base of the left module.\"\"\"\nopen const BASE: Int = 3;\n\n\"\"\"Twice the base of the left module.\"\"\"\nopen const DOUBLE: Int = BASE * 2;\n";
    let right = left.replace("= 3;", "= 5;").replace("left", "right");
    let main = "import { open left, right };\n\n\"\"\"One opened module and one qualified.\"\"\"\nverb main() -> Int {\n    return DOUBLE + right::DOUBLE + left::BASE + right::BASE;\n}\n";
    let root = project(main, left, &right);
    assert_eq!(run_everywhere(&root), 24);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0010
#[test]
fn the_programs_own_constant_and_an_imported_one_of_one_name_coexist() {
    let main = "import left;\n\n\"\"\"The program's own limit.\"\"\"\nconst LIMIT: Int = 1;\n\n\"\"\"Adds the own limit and the left one.\"\"\"\nverb main() -> Int {\n    return LIMIT + left::LIMIT;\n}\n";
    let root = project(main, TEN, TWENTY);
    assert_eq!(run_everywhere(&root), 11);
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0001, REQ-MOD-0010
#[test]
fn a_plain_import_brings_no_unqualified_constant() {
    let main = "import left;\n\n\"\"\"Uses LIMIT unqualified after a plain import.\"\"\"\nverb main() -> Int {\n    return LIMIT;\n}\n";
    let root = project(main, TEN, TWENTY);
    let check = actus(&root, &["check"]);
    assert!(!check.status.success());
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(stderr.contains("undeclared identifier `LIMIT`"), "{stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-MOD-0010
#[test]
fn a_constant_of_one_module_names_the_capacity_of_a_type_of_another_module() {
    let root = std::env::temp_dir().join(format!("actus-constants-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let files = [
        ("Actus.toml", MANIFEST),
        ("src/config/config.act", "\"\"\"Facade.\"\"\"\nopen slots;\n"),
        ("src/config/slots.act", "\"\"\"Number of slots.\"\"\"\nopen const SLOTS: Usize = 4;\n"),
        ("src/holder/holder.act", "\"\"\"Facade.\"\"\"\nopen cell;\n"),
        (
            "src/holder/cell.act",
            "import config;\n\n\"\"\"Cells with a configured capacity.\"\"\"\nopen struct Cells {\n    \"\"\"The cells.\"\"\"\n    erg items: Array[Int, config::SLOTS],\n}\n\n\"\"\"Builds empty cells.\"\"\"\nopen verb empty() -> Cells {\n    return Cells { items: Array[Int, config::SLOTS]() };\n}\n",
        ),
        (
            "src/main.act",
            "import holder;\n\n\"\"\"Builds the cells and exits with 7.\"\"\"\nverb main() -> Int {\n    erg cells: holder::Cells = holder::empty();\n    return 7;\n}\n",
        ),
    ];
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    assert_eq!(run_everywhere(&root), 7);
    let _ = fs::remove_dir_all(root);
}
