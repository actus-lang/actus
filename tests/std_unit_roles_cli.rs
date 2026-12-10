//! A module of the standard library names its siblings without the `std::` prefix
//! (`perform io::Writer for File`), and the declarations of `io` are registered as `std::io`. The
//! role a `perform` of such a module names resolves to its declaration (REQ-TYPE-0025), so the
//! symbol of the performance is the same where it is defined and where it is called.

#![cfg(unix)]

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// REQ-TYPE-0025
#[test]
fn a_standard_library_verb_that_writes_through_a_role_links_and_writes() {
    let root = std::env::temp_dir().join(format!("actus-std-unit-roles-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).expect("create the project");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\n",
    )
    .expect("write the manifest");
    let target = root.join("written.bin");
    let bytes = target
        .to_string_lossy()
        .bytes()
        .map(|byte| format!("append(ins raw, {byte});"))
        .collect::<Vec<_>>()
        .join(" ");
    let source = format!(
        "import {{ open std::fs, open std::io, open std::path }};\n\n\
         \"\"\"Makes a path from raw bytes.\"\"\"\n\
         verb make_path(dat raw: Buffer) -> Path {{\n    \
         erg fallback = Path {{ storage: Buffer[1], platform: PathPlatform.Posix, length: 0, capacity: 1, terminated: 1, }};\n    \
         erg result = path_from_posix(storage: dat raw);\n    \
         return case dat result {{ Result.Ok(value) => value, Result.Err(_) => fallback, }};\n}}\n\n\
         \"\"\"Writes one byte to a file through the writer role of the standard library.\"\"\"\n\
         meta effect(\"filesystem\", \"blocking\")\nverb main() -> Int {{\n    \
         erg raw = Buffer[0];\n    {bytes} append(ins raw, 0);\n    erg path = make_path(raw: dat raw);\n    \
         erg contents = Buffer[0];\n    append(ins contents, 65);\n    \
         erg written = write_and_flush(path: abs path, contents: abs contents);\n    \
         return case dat written {{\n        Result.Ok(_) => 0,\n        Result.Err(_) => 1,\n    }};\n}}\n"
    );
    fs::write(root.join("src/main.act"), source).expect("write main");
    let lock = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("lock")
        .current_dir(&root)
        .output()
        .expect("lock");
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    for backend in backends() {
        let binary = root.join(format!("prog-{backend}"));
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .current_dir(&root)
            .output()
            .expect("build");
        assert!(build.status.success(), "{backend}: {}", String::from_utf8_lossy(&build.stderr));
        let _ = fs::remove_file(&target);
        let run = Command::new(&binary).output().expect("run");
        assert_eq!(run.status.code(), Some(0), "{backend}");
        assert_eq!(fs::read(&target).expect("the file"), b"A", "{backend}");
    }
    let _ = fs::remove_dir_all(root);
}
