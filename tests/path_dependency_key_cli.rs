//! The key of a path dependency names the package as a whole, as the key of a
//! registry dependency does: `import <key>;` reaches the root file `lib.act` of
//! the package and `<key>::<module>` a module of it (REQ-PKG-0070).

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const BUILD: &str = "[build]\ntarget = \"host\"\nprofile = \"debug\"\nruntime = \"std\"\n";

fn root_of(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-path-key-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    root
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

fn backends() -> Vec<&'static str> {
    let backends: Vec<&str> = [
        #[cfg(feature = "llvm")]
        "llvm",
        #[cfg(feature = "cranelift")]
        "cranelift",
    ]
    .to_vec();
    assert!(!backends.is_empty(), "no native backend is enabled");
    backends
}

fn manifest(dependencies: &str) -> String {
    format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[dependencies]\n{dependencies}\n{BUILD}"
    )
}

/// The library package `wire` of one module, `frames`, that has the verb `frame`.
fn wire_package(root: &Path, directory: &str, offset: u32) {
    write(
        root,
        &format!("{directory}/Actus.toml"),
        &format!(
            "[package]\nname = \"wire\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n\n{BUILD}"
        ),
    );
    write(root, &format!("{directory}/src/lib.act"), "open frames;\n");
    write(root, &format!("{directory}/src/frames/frames.act"), "open body;\n");
    write(
        root,
        &format!("{directory}/src/frames/body.act"),
        &format!(
            "\"\"\"Adds the offset of the package.\"\"\"\nopen verb frame(abs length: Int) -> Int {{ return length + {offset}; }}\n"
        ),
    );
}

fn lock_and_run(root: &Path) -> Vec<Option<i32>> {
    let lock = actus(root, &["lock"]);
    assert!(lock.status.success(), "{}", String::from_utf8_lossy(&lock.stderr));
    let check = actus(root, &["check", "--strict"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    backends()
        .into_iter()
        .map(|backend| actus(root, &["run", "--backend", backend]).status.code())
        .collect()
}

/// REQ-PKG-0070
///
/// The key `wire` names the package, and `frames` is a module of it.
#[test]
fn the_key_of_a_path_dependency_names_the_package_and_its_modules_follow() {
    let root = root_of("whole");
    write(&root, "Actus.toml", &manifest("wire = { path = \"deps/wire\" }\n"));
    write(
        &root,
        "src/main.act",
        "import wire::frames;\n\n\"\"\"Calls the frame of the module.\"\"\"\nverb main() -> Int {\n    return frames::frame(length: abs 1);\n}\n",
    );
    wire_package(&root, "deps/wire", 1);
    for status in lock_and_run(&root) {
        assert_eq!(status, Some(2));
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0070
///
/// The key need not be the name of the package or of a module of it.
#[test]
fn the_key_of_a_path_dependency_need_not_name_a_module() {
    let root = root_of("renamed");
    write(&root, "Actus.toml", &manifest("w = { path = \"deps/wire\" }\n"));
    write(
        &root,
        "src/main.act",
        "import w::frames;\n\n\"\"\"Calls the frame of the module.\"\"\"\nverb main() -> Int {\n    return frames::frame(length: abs 1);\n}\n",
    );
    wire_package(&root, "deps/wire", 1);
    for status in lock_and_run(&root) {
        assert_eq!(status, Some(2));
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0070
///
/// The root file of the package is what `import <key>;` reaches.
#[test]
fn import_of_the_key_reaches_the_root_file_of_the_package() {
    let root = root_of("root-file");
    write(&root, "Actus.toml", &manifest("w = { path = \"deps/wire\" }\n"));
    write(
        &root,
        "src/main.act",
        "import w;\n\n\"\"\"Calls the frame through the root file of the package.\"\"\"\nverb main() -> Int {\n    return w::frame(length: abs 1);\n}\n",
    );
    wire_package(&root, "deps/wire", 1);
    for status in lock_and_run(&root) {
        assert_eq!(status, Some(2));
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0070
///
/// A key that is no name a program can import is a manifest error, as for a
/// registry dependency.
#[test]
fn a_key_that_is_not_a_module_name_is_rejected() {
    let root = root_of("invalid-key");
    write(&root, "Actus.toml", &manifest("my-wire = { path = \"deps/wire\" }\n"));
    write(&root, "src/main.act", "verb main() -> Int { return 0; }\n");
    wire_package(&root, "deps/wire", 1);
    let lock = actus(&root, &["lock"]);
    assert!(!lock.status.success());
    let message = String::from_utf8_lossy(&lock.stderr);
    assert!(message.contains("E1800"), "{message}");
    assert!(
        message.contains(
            "dependency `my-wire`: `my-wire` is the name the program imports and must be a valid module name"
        ),
        "{message}"
    );
    let _ = fs::remove_dir_all(root);
}

/// REQ-PKG-0070
///
/// A package that is no library has no root file for `import <key>;` to reach,
/// whatever module it names like the key.
#[test]
fn a_package_whose_module_is_named_like_its_key_is_no_longer_reached_without_being_a_library() {
    let root = root_of("module-key");
    write(&root, "Actus.toml", &manifest("old = { path = \"deps/old\" }\n"));
    write(
        &root,
        "src/main.act",
        "import old;\n\n\"\"\"Calls the frame of the module.\"\"\"\nverb main() -> Int {\n    return old::frame(length: abs 1);\n}\n",
    );
    write(
        &root,
        "deps/old/Actus.toml",
        &format!(
            "[package]\nname = \"old\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n{BUILD}"
        ),
    );
    write(&root, "deps/old/src/old/old.act", "open body;\n");
    write(
        &root,
        "deps/old/src/old/body.act",
        "\"\"\"Frame.\"\"\"\nopen verb frame(abs length: Int) -> Int { return length + 1; }\n",
    );
    let check = actus(&root, &["check"]);
    assert!(!check.status.success());
    let message = String::from_utf8_lossy(&check.stderr);
    assert!(message.contains("E1800"), "{message}");
    assert!(message.contains("is not a library"), "{message}");
    assert!(message.contains("`src/lib.act`"), "{message}");
    let _ = fs::remove_dir_all(root);
}

/// The two packages `wire`, one per directory, each with a module that declares
/// a struct `Animal` and a role `Speaker` performed for it.
fn animal_packages(root: &Path) {
    for (directory, offset) in [("deps/home", 10), ("deps/work", 20)] {
        write(
            root,
            &format!("{directory}/Actus.toml"),
            &format!(
                "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nkind = \"library\"\n\n{BUILD}",
                &directory[5..]
            ),
        );
        write(root, &format!("{directory}/src/lib.act"), "open wire;\n");
        write(root, &format!("{directory}/src/wire/wire.act"), "open body;\n");
        write(
            root,
            &format!("{directory}/src/wire/body.act"),
            &format!(
                "open role Speaker {{ verb speak(abs self: Self) -> Int; }}\nopen struct Animal {{ n: Int }}\nopen perform Speaker for Animal {{ verb speak(abs self: Animal) -> Int {{ return self.n + {offset}; }} }}\nopen verb make_animal(abs n: Int) -> Animal {{ return Animal {{ n: n }}; }}\nopen verb say(abs who: dynamic Speaker) -> Int {{ return speak(self: abs who); }}\n"
            ),
        );
    }
}

fn animal_symbols(first: &str, second: &str) -> String {
    let root = root_of("symbols");
    write(
        &root,
        "Actus.toml",
        &manifest(&format!(
            "{first} = {{ path = \"deps/home\" }}\n{second} = {{ path = \"deps/work\" }}\n"
        )),
    );
    write(
        &root,
        "src/main.act",
        &format!(
            "import {first}::wire as left;\nimport {second}::wire as right;\nverb pass_through[T](abs item: T) -> Int {{ return 1; }}\nverb main() -> Int {{\n    erg a: left::Animal = left::make_animal(n: abs 1);\n    erg b: right::Animal = right::make_animal(n: abs 2);\n    return left::say(who: abs a) + right::say(who: abs b) + pass_through(item: abs a) + pass_through(item: abs b);\n}}\n"
        ),
    );
    animal_packages(&root);
    assert!(actus(&root, &["lock"]).status.success());
    let mut symbols = Vec::new();
    for backend in backends() {
        let object = root.join(format!("native-{backend}.obj"));
        let build = actus(
            &root,
            &["build", "--emit", "obj", "--backend", backend, "-o", object.to_str().expect("path")],
        );
        assert!(build.status.success(), "{backend}: {}", String::from_utf8_lossy(&build.stderr));
        symbols.push(fs::read_to_string(object.with_extension("obj.symbols")).expect("symbols"));
    }
    let _ = fs::remove_dir_all(root);
    symbols.join("\n")
}

/// REQ-PKG-0070, REQ-CG-0018, REQ-CG-0020
///
/// Renaming the keys of two path packages changes no symbol: the packages are
/// named by their manifests, and a type or role that both declare by identity.
#[test]
fn renaming_the_keys_of_path_packages_changes_no_symbol() {
    let before = animal_symbols("alias_a", "alias_b");
    let after = animal_symbols("renamed_one", "renamed_two");
    assert_eq!(before, after);
    assert!(!before.contains("alias_") && !before.contains("renamed_"), "{before}");
    assert!(before.contains("home_3a_3aAnimal") && before.contains("work_3a_3aAnimal"), "{before}");
}
