//! The budget of `meta bounded` reads the contract of a callee in another module as it reads one
//! of its own module (REQ-EFF-0011).

use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// A directory of a project, removed when the test ends.
struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Whether `actus check` accepts the project of `files`, and what it writes.
fn check(label: &str, files: &[(&str, &str)]) -> (bool, String) {
    let root = std::env::temp_dir().join(format!("actus-bounded-{}-{label}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let project = Project(root);
    let manifest =
        "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
    let lock = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";
    for (path, text) in [("Actus.toml", manifest), ("Actus.lock", lock)].iter().chain(files) {
        let path = project.0.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(&project.0)
        .output()
        .expect("run actus");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

/// REQ-EFF-0011
#[test]
fn a_callee_of_another_module_costs_what_it_declares() {
    let main = "import { lib, };
meta bounded(max_calls: 3u32, max_call_depth: 2u32)
verb run() -> Int {
    return lib::leaf() + lib::twice(n: 1);
}
verb main() -> Int {
    return run();
}
";
    for (declared, accepted) in [
        ("max_iterations: 0u32", false),
        ("max_iterations: 0u32, max_calls: 0u32", false),
        ("max_iterations: 0u32, max_calls: 0u32, max_call_depth: 0u32", true),
    ] {
        let lib = format!(
            "\"\"\"Leaves.\"\"\"
\"\"\"One.\"\"\"
meta bounded({declared})
open verb leaf() -> Int {{ return 1; }}
\"\"\"Twice.\"\"\"
meta bounded({declared})
open verb twice[T](erg n: T) -> T {{ return n; }}
"
        );
        let files = [("src/main.act", main), ("src/lib/lib.act", lib.as_str())];
        let (success, errors) = check("module", &files);
        assert_eq!(success, accepted, "{declared}: {errors}");
        if !accepted {
            assert!(errors.contains("error[E1130]"), "{declared}: {errors}");
            assert!(errors.contains("callee `lib::leaf` declares no"), "{declared}: {errors}");
        }
    }
}
