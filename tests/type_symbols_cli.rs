//! REQ-CG-0020: the native symbol of a generic instance, a performance or a
//! vtable over a type that two packages declare follows the identity of the
//! type, never the local name an importer gave its package.

#[path = "support/file_url.rs"]
mod file_url;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::packages::archive::create_package_archive;
use actus::packages::integrity::sha256_checksum;

/// A `file://` registry, a cache home and a project in one temporary
/// directory that is removed when the test ends.
struct World {
    root: PathBuf,
}

impl World {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-type-symbols-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("project/src")).expect("create the project");
        let world = Self { root };
        world.write(
            "registry/config.json",
            &format!(
                "{{\"dl\":\"{}/archives/{{owner}}/{{name}}/{{version}}.tar\"}}",
                world.registry_url()
            ),
        );
        world
    }

    fn registry_url(&self) -> String {
        file_url::file_url(&self.root.join("registry"))
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }

    /// Publishes `owner/name` at 1.0.0 with `files` (relative to its root).
    fn publish(&self, package: &str, files: &[(&str, &str)]) {
        let (owner, name) = package.split_once('/').expect("owner/name");
        let source = self.root.join(format!("source-{owner}-{name}"));
        let manifest = format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\n");
        fs::create_dir_all(&source).expect("create the package");
        fs::write(source.join("Actus.toml"), manifest).expect("write the package manifest");
        for (relative, text) in files {
            let path = source.join(relative);
            fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            fs::write(path, text).expect("write package file");
        }
        let scratch = self.root.join(format!("scratch-{owner}-{name}.tar"));
        create_package_archive(&source, &scratch).expect("the archive is built");
        let bytes = fs::read(&scratch).expect("read the archive");
        let checksum = sha256_checksum(&bytes);
        let archive = self.root.join(format!("registry/archives/{owner}/{name}/1.0.0.tar"));
        fs::create_dir_all(archive.parent().expect("parent")).expect("create directory");
        fs::write(archive, bytes).expect("write the archive");
        let line = format!(
            "{{\"name\":\"{package}\",\"version\":\"1.0.0\",\"sha256\":\"{checksum}\",\"compiler\":\"0.3.0\",\"runtime\":\"core\",\"dependencies\":[]}}\n"
        );
        let index = self.root.join(format!("registry/index/{package}"));
        fs::create_dir_all(index.parent().expect("parent")).expect("create directory");
        fs::write(index, line).expect("write the index");
    }

    /// Writes the project; `dependencies` are `(local name, package)`.
    fn write_project(&self, dependencies: &[(&str, &str)], main: &str) {
        let mut manifest = format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\n[registries]\nlocal = \"{}\"\n\n[dependencies]\n",
            self.registry_url()
        );
        for (local, dependency) in dependencies {
            manifest.push_str(&format!(
                "{local} = {{ package = \"{dependency}\", version = \"^1.0\", registry = \"local\" }}\n"
            ));
        }
        self.write("project/Actus.toml", &manifest);
        self.write("project/src/main.act", main);
    }

    fn actus(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(self.root.join("project"))
            .env("ACTUS_HOME", self.root.join("home"))
            .output()
            .expect("run the compiler")
    }

    fn lock(&self) {
        let lock = self.actus(&["lock"]);
        assert!(lock.status.success(), "{}", stderr(&lock));
    }

    /// Builds an object with `backend` and returns its symbol manifest and its
    /// bytes.
    fn object(&self, backend: &str) -> (String, Vec<u8>) {
        let object = self.root.join(format!("native-{backend}.obj"));
        let build = self.actus(&[
            "build",
            "--emit",
            "obj",
            "--backend",
            backend,
            "-o",
            object.to_str().expect("path"),
        ]);
        assert!(build.status.success(), "{backend}: {}", stderr(&build));
        let manifest = fs::read_to_string(Path::new(&object).with_extension("obj.symbols"))
            .expect("symbol manifest");
        (manifest, fs::read(&object).expect("object bytes"))
    }

    /// Builds an executable with `backend` and returns its exit code.
    fn run(&self, backend: &str) -> Option<i32> {
        let executable = self.root.join(format!("app-{backend}"));
        let build = self.actus(&[
            "build",
            "--emit",
            "exe",
            "--backend",
            backend,
            "-o",
            executable.to_str().expect("path"),
        ]);
        assert!(build.status.success(), "{backend}: {}", stderr(&build));
        Command::new(&executable).status().expect("run the executable").code()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A package whose `wire` module declares a role, a struct, the performance of
/// the role for the struct and the verbs that use them.
fn wire(offset: i32) -> [(String, String); 3] {
    [
        ("src/lib.act".to_owned(), "open wire;".to_owned()),
        ("src/wire/wire.act".to_owned(), "open body;".to_owned()),
        (
            "src/wire/body.act".to_owned(),
            format!(
                "open role Speaker {{ verb speak(abs self: Self) -> Int; }}\nopen struct Animal {{ n: Int }}\nopen perform Speaker for Animal {{ verb speak(abs self: Animal) -> Int {{ return self.n + {offset}; }} }}\nopen verb make_animal(abs n: Int) -> Animal {{ return Animal {{ n: n }}; }}\nopen verb say(abs who: dynamic Speaker) -> Int {{ return speak(self: abs who); }}\n"
            ),
        ),
    ]
}

fn publish_wire(world: &World, package: &str, offset: i32) {
    let files = wire(offset);
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    world.publish(package, &files);
}

fn main_source(first: &str, second: &str) -> String {
    format!(
        "import {first}; import {second};\nstruct Count {{ n: Int }}\nverb pass_through[T](abs item: T) -> Int {{ return 1; }}\nverb main() -> Int {{\n    erg a: {first}::Animal = {first}::make_animal(n: abs 1);\n    erg b: {second}::Animal = {second}::make_animal(n: abs 2);\n    erg c: Count = Count {{ n: 0 }};\n    return {first}::say(who: abs a) + {second}::say(who: abs b) + pass_through(item: abs a) + pass_through(item: abs b) + pass_through(item: abs c);\n}}\n"
    )
}

/// A world whose program imports the two `wire` packages under the local names
/// `first` and `second`.
fn world_under(first: &str, second: &str) -> World {
    let world = World::new();
    publish_wire(&world, "home/wire", 10);
    publish_wire(&world, "work/wire", 20);
    world
        .write_project(&[(first, "home/wire"), (second, "work/wire")], &main_source(first, second));
    world.lock();
    world
}

/// The backends this build can run.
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

/// The data symbols of an object that name a vtable, found in its bytes: the
/// manifest lists functions only. A Mach-O object writes every symbol with one
/// leading underscore (`_actus_mod_...`); ELF and COFF write the name as it is.
fn vtable_symbols(object: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(object);
    let mut found = text
        .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
        .map(|word| {
            word.strip_prefix("_actus_mod_")
                .map_or(word.to_owned(), |rest| format!("actus_mod_{rest}"))
        })
        .filter(|word| word.starts_with("actus_mod_") && word.contains("vtable"))
        .collect::<Vec<_>>();
    found.sort();
    found.dedup();
    found
}

/// The performances and the generic instances over two types of
/// one name keep their symbols when the importer renames its dependencies.
///
/// REQ-CG-0020
#[test]
fn symbols_of_shared_types_do_not_depend_on_the_local_name_of_a_package() {
    let first = world_under("alias_a", "alias_b");
    let second = world_under("renamed_one", "renamed_two");
    for backend in backends() {
        let (before, _) = first.object(backend);
        let (after, _) = second.object(backend);
        assert_eq!(before, after, "{backend}");
        assert!(!before.contains("alias_") && !before.contains("renamed_"), "{backend}: {before}");
        // The types are named by the package that holds them.
        assert!(before.contains("home_2fwire_3a_3aAnimal"), "{backend}: {before}");
        assert!(before.contains("work_2fwire_3a_3aAnimal"), "{backend}: {before}");
        // A type with one declaration keeps its bare name.
        assert!(before.contains("pass_5fthrough_25Count"), "{backend}: {before}");
    }
}

/// The vtable of a role and a type that two packages declare is
/// named by their identities.
///
/// REQ-CG-0020
#[test]
fn vtables_of_shared_roles_do_not_depend_on_the_local_name_of_a_package() {
    let first = world_under("alias_a", "alias_b");
    let second = world_under("renamed_one", "renamed_two");
    for backend in backends() {
        let before = vtable_symbols(&first.object(backend).1);
        let after = vtable_symbols(&second.object(backend).1);
        assert_eq!(before.len(), 2, "{backend}: {before:?}");
        assert_eq!(before, after, "{backend}");
        assert!(before.iter().all(|name| !name.contains("alias_") && !name.contains("renamed_")));
        assert!(before.iter().any(|name| name.contains("home_2fwire_3a_3aSpeaker")), "{before:?}");
    }
}

/// The program that names the symbols still links and runs: each
/// package answers through its own performance and its own vtable.
///
/// REQ-CG-0020
#[test]
fn a_program_over_shared_types_runs_on_every_backend() {
    let world = world_under("renamed_one", "renamed_two");
    for backend in backends() {
        assert_eq!(world.run(backend), Some(36), "{backend}");
    }
}

/// A same-named type in another package changes the symbols of
/// the declarations that name it, and no others.
///
/// REQ-CG-0020
#[test]
fn a_same_named_type_in_another_package_leaves_the_other_symbols_alone() {
    let alone = World::new();
    publish_wire(&alone, "home/wire", 10);
    alone.write_project(
        &[("alias_a", "home/wire")],
        "import alias_a;\nstruct Count { n: Int }\nverb pass_through[T](abs item: T) -> Int { return 1; }\nverb main() -> Int {\n    erg c: Count = Count { n: 0 };\n    erg a: alias_a::Animal = alias_a::make_animal(n: abs 1);\n    return alias_a::say(who: abs a) + pass_through(item: abs c);\n}\n",
    );
    alone.lock();
    let together = world_under("alias_a", "alias_b");
    for backend in backends() {
        let (before, _) = alone.object(backend);
        let (after, _) = together.object(backend);
        // `Animal` has one declaration alone and two together; the instance over `Count`
        // and the verbs of the package are the same either way.
        assert!(before.contains("actus_root__verb_pass_5fthrough_25Count"), "{before}");
        assert!(after.contains("actus_root__verb_pass_5fthrough_25Count"), "{after}");
        assert!(before.contains("actus_mod_11_home_2fwire__verb_say"), "{before}");
        assert!(after.contains("actus_mod_11_home_2fwire__verb_say"), "{after}");
        assert!(before.contains("Speaker_Animal"), "{backend}: {before}");
        assert!(!before.contains("home_2fwire_3a_3aAnimal"), "{backend}: {before}");
    }
}

/// Two modules of the program's own package that declare a type of
/// one name are named by the package and the module.
///
/// REQ-CG-0020
#[test]
fn types_of_two_modules_of_one_package_are_named_by_package_and_module() {
    let world = World::new();
    world.write_project(
        &[],
        "import wire_home; import wire_work;\nverb pass_through[T](abs item: T) -> Int { return 1; }\nverb main() -> Int {\n    erg a: wire_home::Animal = wire_home::make_animal(n: abs 1);\n    erg b: wire_work::Animal = wire_work::make_animal(n: abs 2);\n    return wire_home::say(who: abs a) + wire_work::say(who: abs b) + pass_through(item: abs a);\n}\n",
    );
    for (module, offset) in [("wire_home", 10), ("wire_work", 20)] {
        let files = wire(offset);
        world.write(&format!("project/src/{module}/{module}.act"), "open body;");
        world.write(&format!("project/src/{module}/body.act"), &files[2].1);
    }
    for backend in backends() {
        let (symbols, bytes) = world.object(backend);
        assert!(symbols.contains("app_3a_3awire_5fhome_3a_3aAnimal"), "{backend}: {symbols}");
        assert!(symbols.contains("app_3a_3awire_5fwork_3a_3aAnimal"), "{backend}: {symbols}");
        assert!(
            vtable_symbols(&bytes).iter().any(|name| name.contains("app_3a_3awire_5fhome")),
            "{backend}"
        );
        assert_eq!(world.run(backend), Some(34), "{backend}");
    }
}

/// The vtable symbols are found whether the object writes them as ELF and COFF do
/// or with the leading underscore of Mach-O.
#[test]
fn vtable_symbols_are_found_with_and_without_the_macho_underscore() {
    let object = b"\0actus_mod_1_vtable_A\0_actus_mod_2_vtable_B\0_other_vtable\0main\0";
    assert_eq!(vtable_symbols(object), ["actus_mod_1_vtable_A", "actus_mod_2_vtable_B"]);
}
