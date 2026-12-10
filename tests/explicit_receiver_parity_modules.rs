//! The explicit receiver call across the modules of one program (ADR-0134,
//! step B0): a verb or a role method that a module opens is called as the
//! method form called it, and a verb that the module keeps private is rejected
//! as the method form rejected it. The method form reported the private verb
//! as an unknown method (`E1036`); the explicit form reports the private verb
//! itself (`E1109`).
#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Writes the project of `sources` (paths under `src/`) and checks it.
fn check_project(name: &str, sources: &[(&str, &str)]) -> Output {
    let root: PathBuf = std::env::temp_dir()
        .join(format!("actus-explicit-parity-modules-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        format!("[package]\nname = \"parity-{name}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n"),
    )
    .expect("write manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 4\nruntime = \"core\"\npackage = []\n")
        .expect("write lockfile");
    for (path, source) in sources {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, source).expect("write source");
    }
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .current_dir(&root)
        .args(["check", "src/main.act"])
        .output()
        .expect("start the check");
    let _ = fs::remove_dir_all(root);
    output
}

const LIB: &str = "open struct T { n: Int, }\n\
open role Op { verb val(abs self: Self) -> Int; }\n\
open perform Op for T { verb val(abs self: T) -> Int { return self.n; } }\n\
open verb pub_get(abs self: T) -> Int { return self.n; }\n\
verb secret_get(abs self: T) -> Int { return self.n; }\n";

fn project(call: &str) -> Output {
    let main = format!(
        "import {{\n    open lib,\n}};\n\n\
         verb main() -> Int {{ erg t = T {{ n: 1, }}; abs v = ref t; erg x: Int = {call}; return 0; }}\n"
    );
    check_project(
        "calls",
        &[("main.act", &main), ("lib/lib.act", "open shapes;\n"), ("lib/shapes.act", LIB)],
    )
}

/// REQ-TYPE-0012
#[test]
fn an_open_verb_of_a_module_is_called_with_a_receiver_argument() {
    let output = project("pub_get(self: abs v)");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-TYPE-0012
#[test]
fn a_role_method_performed_in_a_module_is_called_with_a_receiver_argument() {
    let output = project("val(self: abs v)");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-TYPE-0012
#[test]
fn an_open_verb_of_a_module_is_called_by_its_qualified_name() {
    let output = project("lib::pub_get(self: abs v)");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-TYPE-0012
#[test]
fn a_private_verb_of_a_module_is_rejected_with_a_receiver_argument() {
    for call in ["secret_get(self: abs v)", "lib::secret_get(self: abs v)"] {
        let output = project(call);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{call}: {stderr}");
        assert!(stderr.contains("E1109"), "{call}: {stderr}");
    }
}
