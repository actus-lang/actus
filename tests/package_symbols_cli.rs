//! REQ-CG-0018: a native symbol names the package that holds the module by its
//! canonical identity, never by the alias an importer gave it.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    fs::write(path, text).expect("write file");
}

fn actus(root: &Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// A program `app-main` with a path package `real-pkg` imported as `wire_alias`.
fn project() -> PathBuf {
    let root = std::env::temp_dir().join(format!("actus-package-symbols-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    let build = "[build]\ntarget = \"host\"\nprofile = \"debug\"\nruntime = \"std\"\n";
    write(
        &root,
        "Actus.toml",
        &format!(
            "[package]\nname = \"app-main\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[dependencies]\nwire_alias = {{ path = \"deps/real\" }}\n\n{build}"
        ),
    );
    write(
        &root,
        "deps/real/Actus.toml",
        &format!(
            "[package]\nname = \"real-pkg\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n\n{build}"
        ),
    );
    write(&root, "deps/real/src/lib.act", "open wire_alias;\n");
    write(&root, "deps/real/src/wire_alias/wire_alias.act", "open frame;\n");
    write(
        &root,
        "deps/real/src/wire_alias/frame.act",
        "open verb frame(erg value: Int) -> Int { return value + 1; }\n",
    );
    write(&root, "src/local/local.act", "open step;\n");
    write(
        &root,
        "src/local/step.act",
        "open verb step(erg value: Int) -> Int { return value + 2; }\n",
    );
    write(
        &root,
        "src/main.act",
        "import wire_alias; import local;\nverb main() -> Int { return wire_alias::frame(value: 0) + local::step(value: 0); }\n",
    );
    root
}

/// REQ-CG-0018, REQ-PKG-0070
#[test]
fn modules_of_the_root_and_of_a_path_package_are_named_by_their_manifest_names() {
    let root = project();
    let lock = actus(&root, &["lock"]);
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    let object = root.join("out.obj");
    let build = actus(&root, &["build", "--emit", "obj", "-o", object.to_str().expect("path")]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let symbols =
        fs::read_to_string(object.with_extension("obj.symbols")).expect("symbol manifest");
    // `real-pkg` is the package and `wire_alias` the key that names it as a whole, so the
    // verb lives in the root of the package; `app-main` holds `local`.
    assert!(symbols.contains("actus_mod_10_real_2dpkg__verb_frame"), "{symbols}");
    assert!(symbols.contains("actus_mod_10_app_2dmain_5_local__verb_step"), "{symbols}");
    let _ = fs::remove_dir_all(root);
}
