//! A constant whose value leads back to itself has no value, and `actus check`
//! reports the cycle with `E1118` at the first declared constant of the cycle
//! (BUG-0260). The driver inlines constants before the analysis runs, so the
//! inlining has to end at a cycle instead of overflowing the compiler's stack.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A project with `Actus.toml` and the given files under `src/`.
fn project(name: &str, sources: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-constant-cycles-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"cycles\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    for (path, source) in sources {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, source).expect("write source");
    }
    // The compiler prints the resolved path; on macOS the temporary directory
    // is behind a symbolic link (`/var` -> `/private/var`).
    fs::canonicalize(&root).expect("resolve fixture path")
}

/// Checks the project and returns the first line of the rejection, with paths
/// relative to the project.
fn rejection(root: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(root)
        .output()
        .expect("run actus check");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "the cycle must be rejected, not crash: {stderr}");
    let _ = fs::remove_dir_all(root);
    let first = stderr.lines().next().unwrap_or_default();
    first.replace(&format!("{}/", root.display()), "")
}

fn single_file(name: &str, main: &str) -> String {
    rejection(&project(name, &[("main.act", main)]))
}

/// BUG-0260
#[test]
fn a_used_constant_that_names_itself_is_e1118() {
    let main = "const A: Int = A;\n\nverb main() -> Int {\n    return A;\n}\n";
    assert_eq!(
        single_file("self", main),
        "src/main.act: error[E1118] at 1:1: constant `A` participates in a cyclic initializer"
    );
}

/// BUG-0260
#[test]
fn a_used_two_step_cycle_is_e1118_at_its_first_constant() {
    let main =
        "const A: Int = B;\nconst B: Int = A + 1;\n\nverb main() -> Int {\n    return B;\n}\n";
    assert_eq!(
        single_file("two-step", main),
        "src/main.act: error[E1118] at 1:1: constant `A` participates in a cyclic initializer"
    );
}

/// BUG-0260
#[test]
fn a_constant_that_only_uses_a_cycle_is_not_named_for_it() {
    let main = "const C: Int = B;\nconst A: Int = B;\nconst B: Int = A;\n\nverb main() -> Int {\n    return C;\n}\n";
    assert_eq!(
        single_file("user", main),
        "src/main.act: error[E1118] at 2:1: constant `A` participates in a cyclic initializer"
    );
}

/// BUG-0260
#[test]
fn a_cycle_through_a_module_facade_is_e1118_in_its_module() {
    let limits = "\"\"\"First limit.\"\"\"\nopen const A: Int = B;\n\n\"\"\"Second limit.\"\"\"\nopen const B: Int = A + 1;\n";
    let facade = "\"\"\"Facade.\"\"\"\nopen limits;\n";
    for (label, main) in [
        ("qualified", "import { lib };\n\nverb main() -> Int {\n    return lib::A;\n}\n"),
        ("opened", "import { open lib };\n\nverb main() -> Int {\n    return A;\n}\n"),
    ] {
        let root = project(
            label,
            &[("main.act", main), ("lib/lib.act", facade), ("lib/limits.act", limits)],
        );
        assert_eq!(
            rejection(&root),
            "src/lib/limits.act: error[E1118] at 2:6: constant `lib::A` participates in a cyclic initializer",
            "{label}"
        );
    }
}

/// BUG-0260
#[test]
fn a_cycle_in_a_const_generic_argument_is_e1118() {
    let main = "const A: Usize = B;\nconst B: Usize = A;\n\nverb size[N: Usize]() -> Int {\n    return 0;\n}\n\nverb main() -> Int {\n    return size[A]();\n}\n";
    assert_eq!(
        single_file("generic", main),
        "src/main.act: error[E1118] at 1:1: constant `A` participates in a cyclic initializer"
    );
}

/// BUG-0260
#[test]
fn a_cycle_in_an_array_length_is_e1118() {
    let main = "const A: Usize = B;\nconst B: Usize = A;\n\nstruct Cells {\n    erg items: Array[Int, B],\n}\n\nverb main() -> Int {\n    erg cells: Array[Int, A] = Array[Int, A]();\n    return cells[0];\n}\n";
    assert_eq!(
        single_file("array", main),
        "src/main.act: error[E1118] at 1:1: constant `A` participates in a cyclic initializer"
    );
}
