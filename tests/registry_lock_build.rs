//! ADR-0139 rules R7, R9 and R10 end to end: `actus lock` resolves registry
//! packages into `Actus.lock`, and `check`, `run` and `build` use them from
//! the cache. Registries are temporary directories read through `file://`; no
//! test touches the network.

#[path = "support/file_url.rs"]
mod file_url;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::ActusLock;
use actus::packages::archive::create_package_archive;
use actus::packages::integrity::sha256_checksum;

/// A `file://` registry, a cache home and a project, in one temporary
/// directory that is removed when the test ends.
struct World {
    root: PathBuf,
}

impl World {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-registry-build-{}-{}",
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

    fn project(&self) -> PathBuf {
        self.root.join("project")
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }

    /// Publishes `package` at `version` to the registry. `dependencies` are
    /// `(local name, package, requirement)`; `files` are the files of the
    /// package, relative to its root. Returns the archive checksum.
    fn publish(
        &self,
        package: &str,
        version: &str,
        dependencies: &[(&str, &str, &str)],
        files: &[(&str, &str)],
    ) -> String {
        let (owner, name) = package.split_once('/').expect("owner/name");
        let source = self.root.join(format!("source-{owner}-{name}-{version}"));
        let mut manifest = format!(
            "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[registries]\nlocal = \"{}\"\n\n[dependencies]\n",
            self.registry_url()
        );
        for (local, dependency, requirement) in dependencies {
            manifest.push_str(&format!(
                "{local} = {{ package = \"{dependency}\", version = \"{requirement}\", registry = \"local\" }}\n"
            ));
        }
        fs::create_dir_all(&source).expect("create the package");
        fs::write(source.join("Actus.toml"), manifest).expect("write the package manifest");
        for (relative, text) in files {
            let path = source.join(relative);
            fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            fs::write(path, text).expect("write package file");
        }
        let scratch = self.root.join(format!("scratch-{owner}-{name}-{version}.tar"));
        create_package_archive(&source, &scratch).expect("the archive is built");
        let bytes = fs::read(&scratch).expect("read the archive");
        let checksum = sha256_checksum(&bytes);
        let archive = self.root.join(format!("registry/archives/{owner}/{name}/{version}.tar"));
        fs::create_dir_all(archive.parent().expect("parent")).expect("create directory");
        fs::write(archive, bytes).expect("write the archive");
        self.add_index_line(package, version, &checksum, dependencies);
        checksum
    }

    fn add_index_line(
        &self,
        package: &str,
        version: &str,
        checksum: &str,
        dependencies: &[(&str, &str, &str)],
    ) {
        let edges = dependencies
            .iter()
            .map(|(local, dependency, requirement)| {
                format!(
                    "{{\"name\":\"{local}\",\"package\":\"{dependency}\",\"requirement\":\"{requirement}\",\"registry\":\"{}\"}}",
                    self.registry_url()
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let line = format!(
            "{{\"name\":\"{package}\",\"version\":\"{version}\",\"sha256\":\"{checksum}\",\"compiler\":\"0.3.0\",\"runtime\":\"core\",\"dependencies\":[{edges}]}}\n"
        );
        let path = self.root.join(format!("registry/index/{package}"));
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        let mut lines = fs::read_to_string(&path).unwrap_or_default();
        lines.push_str(&line);
        fs::write(path, lines).expect("write the index");
    }

    /// The manifest and main source of the project; `dependencies` are
    /// `(local name, package, requirement)` on the registry of this world.
    fn write_project(&self, dependencies: &[(&str, &str, &str)], main: &str) {
        let mut manifest = format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[registries]\nlocal = \"{}\"\n\n[dependencies]\n",
            self.registry_url()
        );
        for (local, dependency, requirement) in dependencies {
            manifest.push_str(&format!(
                "{local} = {{ package = \"{dependency}\", version = \"{requirement}\", registry = \"local\" }}\n"
            ));
        }
        self.write("project/Actus.toml", &manifest);
        self.write("project/src/main.act", main);
    }

    /// Runs the compiler in the project with this world's cache home.
    fn actus(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(self.project())
            .env("ACTUS_HOME", self.root.join("home"))
            .output()
            .expect("run the compiler")
    }

    fn lock_text(&self) -> String {
        fs::read_to_string(self.project().join("Actus.lock")).expect("read Actus.lock")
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

const CODEC_FILES: [(&str, &str); 3] = [
    ("src/lib.act", "open codec;"),
    ("src/codec/codec.act", "open ops;"),
    (
        "src/codec/ops.act",
        "open verb add(erg left: Int, erg right: Int) -> Int { return left + right; }",
    ),
];

const WIRE_FILES: [(&str, &str); 3] = [
    ("src/lib.act", "open wire;"),
    ("src/wire/wire.act", "open frames;"),
    (
        "src/wire/frames.act",
        "import codec;\nopen verb frame(erg value: Int) -> Int { return codec::add(left: value, right: 2); }",
    ),
];

const MAIN: &str = "import wire; verb main() -> Int { return wire::frame(value: 40); }\n";

/// A world with `work/codec` and `work/wire` (which imports codec) published
/// and a project that imports wire.
fn world_with_wire() -> World {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/wire", "1.0.0", &[("codec", "work/codec", "^1.0")], &WIRE_FILES);
    world.write_project(&[("wire", "work/wire", "^1.0")], MAIN);
    world
}

/// Locks the project of `world` and asserts that it worked.
fn lock(world: &World) {
    let lock = world.actus(&["lock"]);
    assert!(lock.status.success(), "{}", stderr(&lock));
}

/// REQ-PKG-0033, REQ-PKG-0034
#[test]
fn actus_lock_writes_the_registry_packages_with_their_edges() {
    let world = World::new();
    let codec = world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    let wire = world.publish("work/wire", "1.0.0", &[("codec", "work/codec", "^1.0")], &WIRE_FILES);
    world.publish("work/codec", "1.4.0", &[], &CODEC_FILES);
    world.write_project(&[("wire", "work/wire", "^1.0")], MAIN);
    lock(&world);
    let url = world.registry_url();
    let expected = format!(
        "lockfile_version = 4\nruntime = \"core\"\npackage = []\n\n\
         [[registry_package]]\npackage = \"work/codec\"\nversion = \"1.0.0\"\nsource = \"registry+{url}\"\nchecksum = \"{codec}\"\n\n\
         [[registry_package]]\npackage = \"work/wire\"\nversion = \"1.0.0\"\nsource = \"registry+{url}\"\nchecksum = \"{wire}\"\n\n\
         [[registry_package.dependencies]]\nname = \"codec\"\npackage = \"work/codec\"\nregistry = \"{url}\"\nrequirement = \"^1.0\"\n"
    );
    assert_eq!(world.lock_text(), expected, "minimal selection picks codec 1.0.0, not 1.4.0");
    let output = world.actus(&["lock", "--check"]);
    assert!(output.status.success(), "{}", stderr(&output));
}

/// REQ-PKG-0034
#[test]
fn locking_twice_writes_the_same_bytes() {
    let world = world_with_wire();
    lock(&world);
    let first = world.lock_text();
    lock(&world);
    assert_eq!(first, world.lock_text());
}

/// REQ-PKG-0034
#[test]
fn a_manifest_without_registry_dependencies_keeps_its_lockfile() {
    let world = World::new();
    world.write("project/Actus.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\n");
    world.write("project/src/main.act", "verb main() -> Int { return 1; }\n");
    world.write(
        "local/Actus.toml",
        "[package]\nname = \"local\"\nversion = \"0.2.0\"\nkind = \"library\"\n",
    );
    world.write("local/src/lib.act", "open local;");
    world.write("local/src/local/local.act", "open ops;");
    world.write("local/src/local/ops.act", "open verb one() -> Int { return 1; }");
    for dependencies in ["", "[dependencies]\nlocal = { path = \"../local\" }\n"] {
        let manifest = format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n{dependencies}");
        world.write("project/Actus.toml", &manifest);
        lock(&world);
        let unchanged = ActusLock::generate_from_manifest(&world.project().join("Actus.toml"))
            .expect("the lockfile generates")
            .serialize()
            .expect("it serializes");
        assert_eq!(world.lock_text(), unchanged);
        assert!(!world.lock_text().contains("registry_package"));
    }
}

/// REQ-PKG-0064
#[test]
fn a_registry_package_that_is_a_library_attaches_and_imports_as_before() {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    let mut files = CODEC_FILES.to_vec();
    files.push((
        "Actus.toml",
        "[package]\nname = \"codec\"\nversion = \"1.0.0\"\nkind = \"library\"\n",
    ));
    files.push((
        "src/lib.act",
        "\"\"\"Root.\"\"\"\n\n\"\"\"Re-export the codec module.\"\"\"\nopen codec;\n",
    ));
    world.publish("work/codec", "1.1.0", &[], &files);
    world.write_project(
        &[("codec", "work/codec", "=1.1.0")],
        "import codec; verb main() -> Int { return codec::add(left: 40, right: 2); }\n",
    );
    lock(&world);
    let check = world.actus(&["check"]);
    assert!(check.status.success(), "{}", stderr(&check));
    let run = world.actus(&["run"]);
    assert_eq!(run.status.code(), Some(42), "{}", stderr(&run));
}

/// REQ-PKG-0008, REQ-PKG-0035
#[test]
fn two_owners_packages_with_one_name_are_imported_under_two_local_names_in_one_program() {
    let world = World::new();
    let wire = |owner_offset: &'static str| {
        [
            ("src/lib.act", "open wire;"),
            ("src/wire/wire.act", "open frames;"),
            (
                "src/wire/frames.act",
                if owner_offset == "2" {
                    "open verb home_frame(erg value: Int) -> Int { return value + 2; }"
                } else {
                    "open verb work_frame(erg value: Int) -> Int { return value + 3; }"
                },
            ),
        ]
    };
    world.publish("home/wire", "1.0.0", &[], &wire("2"));
    world.publish("work/wire", "1.0.0", &[], &wire("3"));
    world.write_project(
        &[("wire_home", "home/wire", "^1.0"), ("wire_work", "work/wire", "^1.0")],
        "import wire_home; import wire_work::wire as work_wire;\nverb main() -> Int { return wire_home::home_frame(value: 20) + work_wire::work_frame(value: 17); }\n",
    );
    lock(&world);
    let run = world.actus(&["run"]);
    assert_eq!(run.status.code(), Some(42), "{}", stderr(&run));
}

/// REQ-CG-0018
#[test]
fn native_symbols_name_the_owner_and_the_package_and_never_the_local_name() {
    let world = World::new();
    let files = |verb: &'static str| {
        [
            ("src/lib.act", "open wire;"),
            ("src/wire/wire.act", "open frames;"),
            (
                "src/wire/frames.act",
                if verb == "home" {
                    "open verb home_frame(erg value: Int) -> Int { return value + 2; }"
                } else {
                    "open verb work_frame(erg value: Int) -> Int { return value + 3; }"
                },
            ),
        ]
    };
    world.publish("home-labs/wire", "1.0.0", &[], &files("home"));
    world.publish("work/wire", "1.0.0", &[], &files("work"));
    world.write_project(
        &[("alias_a", "home-labs/wire", "^1.0"), ("alias_b", "work/wire", "^1.0")],
        "import alias_a::wire as home_wire; import alias_b::wire as work_wire;\nverb main() -> Int { return home_wire::home_frame(value: 20) + work_wire::work_frame(value: 17); }\n",
    );
    lock(&world);
    let object = world.root.join("native.obj");
    let build = world.actus(&["build", "--emit", "obj", "-o", object.to_str().expect("path")]);
    assert!(build.status.success(), "{}", stderr(&build));
    let symbols =
        fs::read_to_string(object.with_extension("obj.symbols")).expect("symbol manifest");
    assert!(symbols.contains("actus_mod_18_home_2dlabs_2fwire__verb_home_5fframe"), "{symbols}");
    assert!(symbols.contains("actus_mod_11_work_2fwire__verb_work_5fframe"), "{symbols}");
    assert!(!symbols.contains("alias_a") && !symbols.contains("alias_b"), "{symbols}");
}

/// REQ-PKG-0035
#[test]
fn a_program_runs_with_a_registry_package_and_its_transitive_package() {
    let world = world_with_wire();
    lock(&world);
    let check = world.actus(&["check"]);
    assert!(check.status.success(), "{}", stderr(&check));
    let run = world.actus(&["run"]);
    assert_eq!(run.status.code(), Some(42), "{}", stderr(&run));
    let cache = world.root.join("home/cache/registry");
    assert!(cache.is_dir(), "the packages are cached under ACTUS_HOME/cache");
}

/// REQ-PKG-0035
#[test]
fn every_enabled_backend_builds_and_runs_a_registry_package() {
    let world = world_with_wire();
    lock(&world);
    let backends: Vec<&str> = [
        #[cfg(feature = "llvm")]
        "llvm",
        #[cfg(feature = "cranelift")]
        "cranelift",
    ]
    .to_vec();
    assert!(!backends.is_empty(), "no native backend is enabled");
    for backend in backends {
        let executable = world.root.join(format!("app-{backend}"));
        let build = world.actus(&[
            "build",
            "--emit",
            "exe",
            "--backend",
            backend,
            "-o",
            executable.to_str().expect("path"),
        ]);
        assert!(build.status.success(), "{backend}: {}", stderr(&build));
        let status = Command::new(&executable).status().expect("run the executable");
        assert_eq!(status.code(), Some(42), "{backend}");
    }
}

/// REQ-PKG-0035
#[test]
fn a_second_build_uses_the_cache_and_needs_no_registry() {
    let world = world_with_wire();
    lock(&world);
    assert_eq!(world.actus(&["run"]).status.code(), Some(42));
    fs::remove_dir_all(world.root.join("registry")).expect("remove the registry");
    let again = world.actus(&["run"]);
    assert_eq!(again.status.code(), Some(42), "{}", stderr(&again));
}

/// REQ-PKG-0035
#[test]
fn a_registry_archive_that_is_not_what_the_lockfile_names_is_rejected() {
    let world = world_with_wire();
    lock(&world);
    world.write("registry/archives/work/wire/1.0.0.tar", "not the archive");
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    let message = stderr(&check);
    assert!(message.contains("work/wire 1.0.0"), "{message}");
    assert!(message.contains("expected `sha256:"), "{message}");
    assert!(
        !world.root.join("home/cache/registry/").join("..").join("registry").join("x").exists()
    );
}

/// REQ-PKG-0036
#[test]
fn a_lockfile_written_without_a_registry_is_not_enough_to_build() {
    let world = world_with_wire();
    world.write("project/Actus.lock", "lockfile_version = 4\nruntime = \"core\"\npackage = []\n");
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    let message = stderr(&check);
    assert!(message.contains("does not resolve the registry dependency `wire`"), "{message}");
    assert!(message.contains("actus lock"), "{message}");
}

/// REQ-PKG-0037
#[test]
fn a_lockfile_that_the_manifests_do_not_justify_is_out_of_date() {
    let world = world_with_wire();
    lock(&world);
    let manifest = world.project().join("Actus.toml");
    let good = world.lock_text();
    let url = world.registry_url();
    let wire_checksum = good
        .split("work/wire")
        .nth(1)
        .and_then(|rest| rest.split("checksum = \"").nth(1))
        .and_then(|rest| rest.split('"').next())
        .expect("the wire checksum")
        .to_owned();
    let extra = format!(
        "\n[[registry_package]]\npackage = \"work/zzz\"\nversion = \"1.0.0\"\nsource = \"registry+{url}\"\nchecksum = \"{wire_checksum}\"\n"
    );
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "a requirement the entry does not meet",
            good.replace(
                "version = \"1.0.0\"\nsource = \"registry+".to_owned().as_str(),
                "version = \"2.0.0\"\nsource = \"registry+",
            ),
            "requires `^1.0`",
        ),
        (
            "an edge to an entry that is not locked",
            good.replacen(
                "[[registry_package]]\npackage = \"work/codec\"",
                "[[registry_package]]\npackage = \"work/other\"",
                1,
            ),
            "is not locked",
        ),
        ("an entry no dependency reaches", format!("{good}{extra}"), "no dependency reaches"),
        ("a checksum of another form", good.replace(&wire_checksum, "md5:abc"), "not of the form"),
        (
            "an unresolved entry next to resolved ones",
            good.replace(
                "package = []",
                "[[package]]\nname = \"wire\"\nversion = \"^1.0\"\nsource = \"registry\"\n",
            ),
            "does not match the dependencies",
        ),
        (
            "a source that is not a registry",
            good.replace(&format!("registry+{url}"), "elsewhere"),
            "is not `registry+",
        ),
    ];
    for (label, text, expected) in cases {
        let error = ActusLock::parse(&text)
            .and_then(|lock| lock.validate_against_manifest(&manifest))
            .expect_err(label);
        let message = error.to_string();
        assert!(message.contains("Actus.lock is out of date"), "{label}: {message}");
        assert!(message.contains(expected), "{label}: {message}");
    }
    assert!(
        ActusLock::parse(&good).and_then(|lock| lock.validate_against_manifest(&manifest)).is_ok()
    );
}

/// REQ-PKG-0037
#[test]
fn a_package_locked_at_two_versions_or_out_of_order_is_out_of_date() {
    let world = world_with_wire();
    lock(&world);
    let good = world.lock_text();
    let codec = good.split("[[registry_package]]").nth(1).expect("the codec entry").to_owned();
    let second_codec = format!("[[registry_package]]{}", codec.replace("1.0.0", "1.1.0"));
    let wire_entry = "[[registry_package]]\npackage = \"work/wire\"";
    let two_versions = good.replacen(wire_entry, &format!("{second_codec}{wire_entry}"), 1);
    let error = ActusLock::parse(&two_versions).expect_err("two versions of one package");
    assert!(error.to_string().contains("more than one version"), "{error}");
    let entries = good.split("[[registry_package]]").skip(1).collect::<Vec<_>>();
    let swapped = format!(
        "lockfile_version = 4\nruntime = \"core\"\npackage = []\n\n[[registry_package]]{}[[registry_package]]{}",
        entries[1], entries[0]
    );
    let error = ActusLock::parse(&swapped).expect_err("entries out of order");
    assert!(error.to_string().contains("sorted deterministically"), "{error}");
}

/// REQ-PKG-0037
#[test]
fn changing_a_requirement_after_locking_makes_the_lockfile_out_of_date() {
    let world = world_with_wire();
    lock(&world);
    world.write_project(&[("wire", "work/wire", "^2.0")], MAIN);
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    assert!(stderr(&check).contains("Actus.lock is out of date"), "{}", stderr(&check));
}

/// REQ-PKG-0038
#[test]
fn one_local_name_for_two_packages_is_an_error_naming_both_paths() {
    let world = World::new();
    world.publish(
        "work/wire",
        "1.0.0",
        &[],
        &[
            ("src/wire/wire.act", "open ops;"),
            ("src/wire/ops.act", "open verb one() -> Int { return 1; }"),
        ],
    );
    world.publish(
        "home/wire",
        "2.0.0",
        &[],
        &[
            ("src/wire/wire.act", "open ops;"),
            ("src/wire/ops.act", "open verb two() -> Int { return 2; }"),
        ],
    );
    world.publish(
        "work/a",
        "1.0.0",
        &[("wire", "home/wire", "^2.0")],
        &[
            ("src/a/a.act", "open ops;"),
            ("src/a/ops.act", "open verb three() -> Int { return 3; }"),
        ],
    );
    world.write_project(
        &[("a", "work/a", "^1.0"), ("wire", "work/wire", "^1.0")],
        "verb main() -> Int { return 0; }\n",
    );
    lock(&world);
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    let message = stderr(&check);
    assert!(message.contains("the local name `wire` names two packages"), "{message}");
    assert!(message.contains("work/wire 1.0.0 (root -> wire)"), "{message}");
    assert!(message.contains("home/wire 2.0.0 (root -> work/a 1.0.0 -> wire)"), "{message}");
}

/// REQ-PKG-0038
#[test]
fn the_same_package_under_one_local_name_in_two_places_is_one_package() {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/wire", "1.0.0", &[("codec", "work/codec", "^1.0")], &WIRE_FILES);
    world.write_project(
        &[("codec", "work/codec", "^1.0"), ("wire", "work/wire", "^1.0")],
        "import codec; import wire; verb main() -> Int { return codec::add(left: wire::frame(value: 1), right: 39); }\n",
    );
    lock(&world);
    let run = world.actus(&["run"]);
    assert_eq!(run.status.code(), Some(42), "{}", stderr(&run));
}

/// REQ-PKG-0034, REQ-PKG-0021
#[test]
fn actus_lock_reports_requirements_that_cannot_meet_and_writes_nothing() {
    let world = World::new();
    world.publish("work/pkg", "1.2.0", &[], &CODEC_FILES);
    world.publish("work/pkg", "2.0.0", &[], &CODEC_FILES);
    world.publish("work/a", "1.0.0", &[("pkg", "work/pkg", "^1.2")], &CODEC_FILES);
    world.publish("work/b", "1.0.0", &[("pkg", "work/pkg", "^2.0")], &CODEC_FILES);
    world.write_project(
        &[("a", "work/a", "^1"), ("b", "work/b", "^1")],
        "verb main() -> Int { return 0; }\n",
    );
    let lock = world.actus(&["lock"]);
    assert!(!lock.status.success());
    let message = stderr(&lock);
    let url = world.registry_url();
    let pkg = format!("work/pkg ({url})");
    assert!(message.contains(&format!("root -> work/a ({url}) 1.0.0 -> {pkg} ^1.2")), "{message}");
    assert!(message.contains(&format!("root -> work/b ({url}) 1.0.0 -> {pkg} ^2.0")), "{message}");
    assert!(!world.project().join("Actus.lock").exists());
}

/// REQ-PKG-0035
#[test]
fn a_command_that_only_reads_the_project_never_downloads() {
    let world = world_with_wire();
    lock(&world);
    let fmt = world.actus(&["fmt", "--check"]);
    assert!(fmt.status.code().is_some(), "{}", stderr(&fmt));
    assert!(!stderr(&fmt).contains("sha256"), "{}", stderr(&fmt));
    assert!(!world.root.join("home/cache/registry").exists(), "nothing is downloaded");
}

/// The URI of a file, with the path as the language server reads it.
fn file_uri(path: &std::path::Path) -> String {
    file_url::file_url(path)
}

/// The language server's `publishDiagnostics` of `text` opened as `path`,
/// started with this world's cache home. The messages are framed as the
/// protocol says.
fn lsp_diagnostics(world: &World, path: &std::path::Path, text: &str) -> serde_json::Value {
    use std::io::Write;
    use std::process::Stdio;
    let uri = file_uri(path);
    let messages = [
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        serde_json::json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}}),
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        serde_json::json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let input = messages
        .iter()
        .flat_map(|message| {
            let body = serde_json::to_vec(message).expect("serialize");
            format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes().into_iter().chain(body)
        })
        .collect::<Vec<_>>();
    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("lsp")
        .current_dir(world.project())
        .env("ACTUS_HOME", world.root.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the language server");
    child.stdin.take().expect("stdin").write_all(&input).expect("write the messages");
    let output = child.wait_with_output().expect("wait for the language server");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 output");
    stdout
        .split("Content-Length: ")
        .skip(1)
        .filter_map(|frame| frame.split_once("\r\n\r\n"))
        .filter_map(|(_, body)| serde_json::from_str::<serde_json::Value>(body).ok())
        .find(|message| message["method"] == "textDocument/publishDiagnostics")
        .map_or(serde_json::Value::Null, |message| message["params"]["diagnostics"].clone())
}

/// REQ-PKG-0035
#[test]
fn the_language_server_finds_a_cached_registry_package_and_downloads_nothing() {
    let world = world_with_wire();
    lock(&world);
    assert_eq!(world.actus(&["run"]).status.code(), Some(42), "this fills the cache");
    let main = world.project().join("src/main.act");
    let cached = lsp_diagnostics(&world, &main, MAIN);
    assert_eq!(cached, serde_json::json!([]), "the cached package resolves the import");
    // Without the cache the same server cannot see the package, and it does
    // not fetch it: the registry is still there.
    fs::remove_dir_all(world.root.join("home")).expect("empty the cache");
    let uncached = lsp_diagnostics(&world, &main, MAIN);
    assert_ne!(uncached, serde_json::json!([]), "an uncached package is not found");
    assert!(!world.root.join("home/cache/registry").exists(), "the server downloaded nothing");
}
