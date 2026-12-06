//! A verb of a module whose parameter is `dynamic r::Speak`, the role written with its module
//! qualifier, is analysed and built like one that names the role bare (REQ-TYPE-0013,
//! REQ-TYPE-0026, BUG-0192). In released 0.3.0 the check passed and the build failed with
//! `internal compiler error: semantic validation invariant violated: E1099 unknown dynamic role`.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str = "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\n";

const ROLE: &str = "\"\"\"A role to speak.\"\"\"\nopen role Speak {\n    \"\"\"Speaks a number.\"\"\"\n    verb speak(abs self: Self) -> Int;\n}\n";

const MODULE: &str = "import r;\n\n\"\"\"A thing.\"\"\"\nopen struct X {\n    \"\"\"Count.\"\"\"\n    v: Int,\n}\n\n\"\"\"X speaks seven.\"\"\"\nopen perform r::Speak for X {\n    \"\"\"Speaks seven.\"\"\"\n    verb speak(abs self: X) -> Int { return 7; }\n}\n\n\"\"\"Makes an X.\"\"\"\nopen verb make() -> X { return X { v: 0 }; }\n\n\"\"\"Asks a speaker.\"\"\"\nopen verb say(abs who: dynamic r::Speak) -> Int { return speak(self: abs who); }\n";

const MAIN: &str = "import a;\nimport r;\n\n\"\"\"Dispatches through the role the module names with its qualifier.\"\"\"\nverb main() -> Int {\n    erg x: a::X = a::make();\n    return a::say(who: abs x);\n}\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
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

fn project() -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-qualified-dynamic-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    for (path, content) in [
        ("Actus.toml", MANIFEST),
        ("src/main.act", MAIN),
        ("src/a/a.act", MODULE),
        ("src/r/r.act", ROLE),
    ] {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

/// REQ-TYPE-0013, REQ-TYPE-0026, BUG-0192
#[test]
fn a_module_verb_with_a_dynamic_parameter_of_a_qualified_role_checks_builds_and_runs() {
    let root = project();
    let run = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .expect("run actus")
    };
    let lock = run(&["lock"]);
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    let check = run(&["check", "--strict"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    for backend in backends() {
        let output = run(&["run", "--backend", backend]);
        assert_eq!(
            output.status.code(),
            Some(7),
            "{backend}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let _ = fs::remove_dir_all(root);
}
