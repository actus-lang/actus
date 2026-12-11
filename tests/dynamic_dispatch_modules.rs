//! Calls on `abs dynamic` role objects across the modules of one program
//! (ADR-0017, REQ-CG-0012): the verb that takes the object and the performers
//! of its role may live in a module or in the root, in either combination.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, sources: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-dynamic-modules-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        format!("[package]\nname = \"dynamic-modules-{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n"),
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

/// Builds the project on every back end that is built in and checks what the
/// program prints.
fn assert_prints(name: &str, sources: &[(&str, &str)], expected: &str) {
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root: PathBuf = project(&format!("{name}-{backend}"), sources);
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .current_dir(&root)
            .args([
                "build",
                "--backend",
                backend,
                "--emit",
                "exe",
                "-o",
                "main.bin",
                "src/main.act",
            ])
            .output()
            .expect("start the build");
        assert!(
            build.status.success(),
            "{name} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(Path::new(&root).join("main.bin")).output().expect("run");
        assert_eq!(String::from_utf8_lossy(&run.stdout), expected, "{name} on {backend}");
        assert_eq!(run.status.code(), Some(0), "{name} on {backend}");
        let _ = fs::remove_dir_all(root);
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

const IMPORT: &str = "import {\n    open lib,\n};\n\n";
const ROLE: &str = "open role Speaker {\n    verb speak(abs self: Self) -> Int;\n}\nopen verb say(abs who: dynamic Speaker) -> Int { return speak(self: abs who); }\n";

/// REQ-CG-0012, BUG-0156
#[test]
fn a_module_defines_the_verb_and_the_performers_and_the_root_calls_it() {
    let main = format!(
        "{IMPORT}verb main() -> Int {{ erg a = A {{ n: 1, }}; erg b = B {{ n: 2, }}; \
         println(int: say(who: abs a)); println(int: say(who: abs b)); return 0; }}\n"
    );
    let shapes = format!(
        "{ROLE}open struct A {{ n: Int, }}\nopen struct B {{ n: Int, }}\n\
         open perform Speaker for A {{ verb speak(abs self: A) -> Int {{ return self.n + 10; }} }}\n\
         open perform Speaker for B {{ verb speak(abs self: B) -> Int {{ return self.n + 20; }} }}\n"
    );
    assert_prints(
        "module-performers",
        &[("main.act", &main), ("lib/lib.act", "open shapes;\n"), ("lib/shapes.act", &shapes)],
        "11\n22\n",
    );
}

/// REQ-CG-0012, BUG-0156
#[test]
fn the_root_defines_the_performers_and_a_module_defines_only_the_verb() {
    let main = format!(
        "{IMPORT}struct A {{ n: Int, }}\nstruct B {{ n: Int, }}\n\
         perform Speaker for A {{ verb speak(abs self: A) -> Int {{ return self.n + 10; }} }}\n\
         perform Speaker for B {{ verb speak(abs self: B) -> Int {{ return self.n + 20; }} }}\n\
         verb main() -> Int {{ erg a = A {{ n: 1, }}; erg b = B {{ n: 2, }}; \
         println(int: say(who: abs a)); println(int: say(who: abs b)); return 0; }}\n"
    );
    assert_prints(
        "root-performers",
        &[("main.act", &main), ("lib/lib.act", "open shapes;\n"), ("lib/shapes.act", ROLE)],
        "11\n22\n",
    );
}

/// The type of a value that a verb of another module returns is the type
/// that performs the role, so the value is a dynamic object of it.
///
/// REQ-CG-0012
#[test]
fn a_value_that_a_module_returns_is_a_dynamic_object() {
    let main = format!(
        "{IMPORT}verb run() -> Result[Int, Int] {{ erg a = make(n: 1)?; \
         return Ok(say(who: abs a)); }}\n\
         verb main() -> Int {{ erg made = make(n: 2); erg told = run(); \
         println(int: case dat made {{ Result.Ok(a) => say(who: abs a), Result.Err(n) => n, }}); \
         println(int: case dat told {{ Result.Ok(n) => n, Result.Err(n) => n, }}); return 0; }}\n"
    );
    let shapes = format!(
        "{ROLE}open struct A {{ n: Int, }}\n\
         open perform Speaker for A {{ verb speak(abs self: A) -> Int {{ return self.n + 10; }} }}\n\
         open verb make(erg n: Int) -> Result[A, Int] {{ return Ok(A {{ n: n, }}); }}\n"
    );
    assert_prints(
        "returned-object",
        &[("main.act", &main), ("lib/lib.act", "open shapes;\n"), ("lib/shapes.act", &shapes)],
        "12\n11\n",
    );
}
