//! A constant named in a type position (an `Array` capacity, a pack field
//! offset) is the constant of the module that writes the name, whatever other
//! constants of that name the program and its other modules declare
//! (REQ-MOD-0014).

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

/// A project with the manifest and `files` (relative path, text).
fn project(files: &[(&str, &str)]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-constant-identity-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in files.iter().chain(&[("Actus.toml", MANIFEST)]) {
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
    assert!(!backends.is_empty(), "no native backend is enabled");
    backends
}

/// Checks the project and runs it on every backend; returns the exit status.
fn run_everywhere(root: &Path) -> i32 {
    let check = actus(root, &["check", "--strict"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    let statuses = backends()
        .into_iter()
        .map(|backend| {
            let run = actus(root, &["run", "--backend", backend]);
            run.status.code().unwrap_or_else(|| panic!("{backend} did not exit"))
        })
        .collect::<Vec<_>>();
    assert!(statuses.windows(2).all(|pair| pair[0] == pair[1]), "backends disagree: {statuses:?}");
    statuses[0]
}

fn slots_module(name: &str, value: u32) -> [(String, String); 2] {
    [
        (format!("src/{name}/{name}.act"), "\"\"\"Facade.\"\"\"\nopen slots;\n".to_owned()),
        (
            format!("src/{name}/slots.act"),
            format!("\"\"\"Slots of {name}.\"\"\"\nopen const SLOTS: Usize = {value};\n"),
        ),
    ]
}

/// The holder module: its own `SLOTS` of 3 sizes the cells it declares.
const HOLDER_FACADE: &str = "\"\"\"Facade.\"\"\"\nopen cell;\n";
const HOLDER_CELLS: &str = "\"\"\"Slots of the holder.\"\"\"\nopen const SLOTS: Usize = 3;\n\n\"\"\"Cells sized by the slots of the holder.\"\"\"\nopen struct Cells {\n    \"\"\"The cells.\"\"\"\n    erg items: Array[Int, SLOTS],\n}\n\n\"\"\"Builds empty cells.\"\"\"\nopen verb empty() -> Cells {\n    return Cells { items: Array[Int, SLOTS]() };\n}\n";

fn with_modules(main: &str, modules: &[(&str, u32)], extra: &[(&str, &str)]) -> PathBuf {
    let mut files = vec![("src/main.act".to_owned(), main.to_owned())];
    for (name, value) in modules {
        files.extend(slots_module(name, *value));
    }
    files.extend(extra.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())));
    let files = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>();
    project(&files)
}

/// A capacity names the constant of the module that writes it, not the
/// program's own constant of the same name.
///
/// REQ-MOD-0014, BUG-0193
#[test]
fn a_capacity_names_the_constant_of_its_own_module_and_not_the_programs() {
    let main = "import holder;\nimport config;\n\n\"\"\"The program's own SLOTS.\"\"\"\nconst SLOTS: Usize = 9;\n\n\"\"\"Takes exactly three cells.\"\"\"\nverb take(abs items: Array[Int, 3]) -> Int {\n    return 5;\n}\n\n\"\"\"Passes the cells of the holder, then adds the slots of config.\"\"\"\nverb main() -> Int {\n    erg cells: holder::Cells = holder::empty();\n    return take(items: abs cells.items) + config::SLOTS as Int;\n}\n";
    let root = with_modules(
        main,
        &[("config", 4)],
        &[("src/holder/holder.act", HOLDER_FACADE), ("src/holder/cell.act", HOLDER_CELLS)],
    );
    assert_eq!(run_everywhere(&root), 9);
    let _ = fs::remove_dir_all(root);
}

/// Two other modules and the program all declare `SLOTS`; the holder names the
/// one of `config` by its qualifier.
///
/// REQ-MOD-0014, BUG-0193
#[test]
fn a_qualified_capacity_is_the_constant_of_that_module_among_three_of_one_name() {
    let cell = "import config;\n\n\"\"\"Cells sized by the slots of config.\"\"\"\nopen struct Cells {\n    \"\"\"The cells.\"\"\"\n    erg items: Array[Int, config::SLOTS],\n}\n\n\"\"\"Builds empty cells.\"\"\"\nopen verb empty() -> Cells {\n    return Cells { items: Array[Int, config::SLOTS]() };\n}\n";
    let main = "import holder;\nimport other;\n\n\"\"\"The program's own SLOTS.\"\"\"\nconst SLOTS: Usize = 9;\n\n\"\"\"Takes exactly four cells.\"\"\"\nverb take(abs items: Array[Int, 4]) -> Int {\n    return 5;\n}\n\n\"\"\"Passes the cells, then adds the slots of other.\"\"\"\nverb main() -> Int {\n    erg cells: holder::Cells = holder::empty();\n    return take(items: abs cells.items) + other::SLOTS as Int;\n}\n";
    let root = with_modules(
        main,
        &[("config", 4), ("other", 6)],
        &[("src/holder/holder.act", HOLDER_FACADE), ("src/holder/cell.act", cell)],
    );
    assert_eq!(run_everywhere(&root), 11);
    let _ = fs::remove_dir_all(root);
}

fn frame_project(root_constant: &str) -> PathBuf {
    let frame = "\"\"\"Offset of the high byte.\"\"\"\nopen const HI: u16 = 8;\n\n\"\"\"A frame of two bytes.\"\"\"\nopen pack Frame {\n    \"\"\"The storage.\"\"\"\n    erg storage: u16;\n    layout little;\n    fields {\n        \"\"\"The low byte.\"\"\"\n        erg lo: u8 at 0;\n        \"\"\"The high byte.\"\"\"\n        erg hi: u8 at HI;\n    }\n}\n\n\"\"\"Builds a frame.\"\"\"\nopen verb make() -> Frame {\n    return Frame { storage: 0u16 };\n}\n";
    let main = format!(
        "import regs;\n{root_constant}\n\"\"\"Builds a frame.\"\"\"\nverb main() -> Int {{\n    erg frame: regs::Frame = regs::make();\n    return 6;\n}}\n"
    );
    project(&[
        ("src/main.act", &main),
        ("src/regs/regs.act", "\"\"\"Facade.\"\"\"\nopen frame;\n"),
        ("src/regs/frame.act", frame),
    ])
}

/// A pack offset names the constant of the module that declares the pack, not
/// the program's own constant of the same name.
///
/// REQ-MOD-0014, BUG-0193
#[test]
fn a_pack_offset_names_the_constant_of_its_own_module_and_not_the_programs() {
    let root = frame_project("\n\"\"\"The program's own HI.\"\"\"\nconst HI: u16 = 9;\n");
    assert_eq!(run_everywhere(&root), 6);
    let _ = fs::remove_dir_all(root);
}

/// A pack of a module that names its own constant is unchanged when the program
/// declares no constant of that name.
///
/// REQ-MOD-0014
#[test]
fn a_pack_offset_names_the_constant_of_its_module_when_the_program_has_none() {
    let root = frame_project("");
    assert_eq!(run_everywhere(&root), 6);
    let _ = fs::remove_dir_all(root);
}
