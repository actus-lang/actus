//! ADR-0139 rules R2, R8 and R10 end to end: `actus lock --check`, `--upgrade`,
//! `actus add`, `actus vendor`, `--offline` and the yanked report. Registries
//! are temporary directories read through `file://`; no test touches the
//! network.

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

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Marks `version` of `package` as yanked in the registry of `world`.
fn yank(world: &World, package: &str, version: &str) {
    let path = world.root.join(format!("registry/index/{package}"));
    let text = fs::read_to_string(&path).expect("read the index");
    let yanked = text
        .lines()
        .map(|line| {
            if line.contains(&format!("\"version\":\"{version}\"")) {
                line.replacen('{', "{\"yanked\":true,", 1)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(path, format!("{yanked}\n")).expect("write the index");
}

fn manifest_text(world: &World) -> String {
    fs::read_to_string(world.project().join("Actus.toml")).expect("read the manifest")
}

/// REQ-PKG-0039
#[test]
fn lock_check_reads_no_registry_and_a_later_publish_or_yank_cannot_fail_it() {
    let world = world_with_wire();
    lock(&world);
    let before = world.lock_text();
    world.publish("work/wire", "1.0.1", &[("codec", "work/codec", "^1.0")], &WIRE_FILES);
    yank(&world, "work/wire", "1.0.0");
    fs::remove_dir_all(world.root.join("registry")).expect("the registry is gone");
    let check = world.actus(&["lock", "--check"]);
    assert!(check.status.success(), "{}", stderr(&check));
    assert!(stdout(&check).contains("checked"), "{}", stdout(&check));
    assert_eq!(before, world.lock_text(), "--check never writes");
    let offline = world.actus(&["lock", "--check", "--offline"]);
    assert!(offline.status.success(), "{}", stderr(&offline));
}

/// REQ-PKG-0039
#[test]
fn lock_check_rejects_a_lockfile_the_manifests_do_not_justify() {
    let world = world_with_wire();
    lock(&world);
    world.write_project(&[("wire", "work/wire", "^2.0")], MAIN);
    let check = world.actus(&["lock", "--check"]);
    assert!(!check.status.success());
    assert!(stderr(&check).contains("Actus.lock is out of date"), "{}", stderr(&check));
}

/// REQ-PKG-0040
#[test]
fn lock_check_finds_a_cache_entry_made_from_another_archive() {
    let world = world_with_wire();
    lock(&world);
    assert_eq!(world.actus(&["run"]).status.code(), Some(42), "this fills the cache");
    assert!(world.actus(&["lock", "--check"]).status.success(), "a matching cache passes");
    let marker = fs::read_dir(world.root.join("home/cache/registry"))
        .expect("the cache")
        .map(|entry| entry.expect("entry").path().join("work/wire/1.0.0/marker.toml"))
        .find(|path| path.is_file())
        .expect("the marker of wire");
    let text = fs::read_to_string(&marker).expect("read the marker");
    let other = format!("sha256:{}", "9".repeat(64));
    let line = text.lines().find(|line| line.starts_with("archive")).expect("archive line");
    fs::write(&marker, text.replace(line, &format!("archive = \"{other}\""))).expect("tamper");
    let check = world.actus(&["lock", "--check"]);
    assert!(!check.status.success());
    let message = stderr(&check);
    assert!(message.contains("work/wire 1.0.0"), "{message}");
    assert!(message.contains(&other), "{message}");
    fs::remove_dir_all(world.root.join("home")).expect("empty the cache");
    assert!(world.actus(&["lock", "--check"]).status.success(), "an absent entry is not an error");
}

/// REQ-PKG-0040, REQ-PKG-0029
#[test]
fn lock_check_finds_a_cache_entry_whose_files_changed_after_they_were_written() {
    let world = world_with_wire();
    lock(&world);
    assert_eq!(world.actus(&["run"]).status.code(), Some(42), "this fills the cache");
    assert!(world.actus(&["lock", "--check"]).status.success(), "an intact cache passes");
    let frames = fs::read_dir(world.root.join("home/cache/registry"))
        .expect("the cache")
        .map(|entry| {
            entry.expect("entry").path().join("work/wire/1.0.0/package/src/wire/frames.act")
        })
        .find(|path| path.is_file())
        .expect("the frames file of wire");
    let text = fs::read_to_string(&frames).expect("read the file");
    fs::write(&frames, text.replace("right: 2", "right: 3")).expect("change the extracted file");
    let check = world.actus(&["lock", "--check"]);
    assert!(!check.status.success(), "the content hash no longer matches");
    let message = stderr(&check);
    assert!(message.contains("work/wire 1.0.0"), "{message}");
    assert!(message.contains("its files have the checksum"), "{message}");
}

/// REQ-PKG-0068
#[test]
fn lock_names_a_selected_version_that_needs_a_newer_compiler() {
    let world = world_with_wire();
    let index = world.root.join("registry/index/work/wire");
    let text = fs::read_to_string(&index).expect("the index file");
    fs::write(&index, text.replace("\"compiler\":\"0.3.0\"", "\"compiler\":\"99.1.0\""))
        .expect("raise the compiler of wire");
    let lock = world.actus(&["lock"]);
    assert!(!lock.status.success());
    let message = stderr(&lock);
    assert!(
        message.contains(&format!(
            "work/wire 1.0.0 needs actus >= 99.1.0; this is actus {}",
            env!("CARGO_PKG_VERSION")
        )),
        "{message}"
    );
    assert!(!world.project().join("Actus.lock").exists(), "no lockfile is written");
}

/// REQ-PKG-0034, REQ-PKG-0036
#[test]
fn the_library_refuses_to_write_a_lockfile_for_a_registry_dependency_without_a_registry() {
    let world = world_with_wire();
    let manifest = world.project().join("Actus.toml");
    let error = ActusLock::generate_from_manifest(&manifest).expect_err("needs a registry");
    assert!(error.to_string().contains("registry dependency (`wire`)"), "{error}");
    assert!(ActusLock::sync(&manifest).is_err());
    assert!(!world.project().join("Actus.lock").exists(), "nothing was written");
}

/// REQ-PKG-0041
#[test]
fn upgrade_raises_one_value_of_the_manifest_and_keeps_every_other_byte() {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/codec", "1.2.0", &[], &CODEC_FILES);
    world.publish("work/codec", "1.3.0", &[], &CODEC_FILES);
    world.publish("work/codec", "2.0.0", &[], &CODEC_FILES);
    yank(&world, "work/codec", "1.3.0");
    world.write_project(&[], "verb main() -> Int { return 0; }\n");
    let url = world.registry_url();
    let original = format!(
        "# the application\n[package]\nname = \"app\"   # name\nversion = \"0.1.0\"\n\n[registries]\nlocal = \"{url}\"\n\n[dependencies]\n\
         # codec is the low level\ncodec = {{ package = \"work/codec\", version = \"^1.0\", registry = \"local\" }}   # keep me\n"
    );
    world.write("project/Actus.toml", &original);
    let upgrade = world.actus(&["lock", "--upgrade"]);
    assert!(upgrade.status.success(), "{}", stderr(&upgrade));
    assert_eq!(
        manifest_text(&world),
        original.replace("version = \"^1.0\"", "version = \"^1.2.0\""),
        "only the value changed: 1.3.0 is yanked and 2.0.0 is another major"
    );
    assert!(stdout(&upgrade).contains("upgraded `codec`: ^1.0 -> ^1.2.0"), "{}", stdout(&upgrade));
    assert!(world.lock_text().contains("version = \"1.2.0\""), "{}", world.lock_text());
    let again = world.actus(&["lock", "--upgrade"]);
    assert!(stdout(&again).contains("kept `codec`"), "{}", stdout(&again));
    assert_eq!(manifest_text(&world), original.replace("^1.0", "^1.2.0"));
}

/// REQ-PKG-0041
#[test]
fn upgrade_keeps_exact_requirements_ranges_and_dependencies_it_was_not_asked_for() {
    let world = World::new();
    for (package, versions) in
        [("work/codec", ["1.0.0", "1.5.0"]), ("work/wire", ["1.0.0", "1.5.0"])]
    {
        for version in versions {
            world.publish(package, version, &[], &CODEC_FILES);
        }
    }
    world.publish("work/range", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/range", "1.5.0", &[], &CODEC_FILES);
    world.publish("work/other", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/other", "1.5.0", &[], &CODEC_FILES);
    world.write_project(
        &[
            ("codec", "work/codec", "=1.0.0"),
            ("other", "work/other", "^1.0"),
            ("range", "work/range", ">=1.0.0, <2"),
            ("wire", "work/wire", "~1.0"),
        ],
        "verb main() -> Int { return 0; }\n",
    );
    let only = world.actus(&["lock", "--upgrade", "wire"]);
    assert!(only.status.success(), "{}", stderr(&only));
    let text = manifest_text(&world);
    assert!(text.contains("version = \"~1.5.0\""), "{text}");
    assert!(text.contains("version = \"^1.0\""), "`other` was not asked for: {text}");
    assert!(
        text.contains("version = \"=1.0.0\"") && text.contains("version = \">=1.0.0, <2\""),
        "{text}"
    );
    let all = world.actus(&["lock", "--upgrade"]);
    let report = stdout(&all);
    assert!(
        report.contains("kept `codec` at =1.0.0: an exact requirement is left as it is"),
        "{report}"
    );
    assert!(report.contains("kept `range` at >=1.0.0, <2: a range is left as it is"), "{report}");
    let missing = world.actus(&["lock", "--upgrade", "nothing"]);
    assert!(!missing.status.success());
    assert!(
        stderr(&missing).contains("`nothing` is not a registry dependency"),
        "{}",
        stderr(&missing)
    );
}

/// REQ-PKG-0041
#[test]
fn a_failed_upgrade_leaves_the_manifest_as_it_was() {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/wire", "1.0.0", &[("codec", "work/codec", "^1.0")], &WIRE_FILES);
    world.publish("work/wire", "1.1.0", &[("codec", "work/codec", "^2.0")], &WIRE_FILES);
    world.write_project(&[("wire", "work/wire", "^1.0")], MAIN);
    let original = manifest_text(&world);
    let upgrade = world.actus(&["lock", "--upgrade"]);
    assert!(!upgrade.status.success(), "wire 1.1.0 needs a codec 2 that is not published");
    assert_eq!(manifest_text(&world), original);
    assert!(!world.project().join("Actus.lock").exists());
}

/// REQ-PKG-0042
#[test]
fn add_writes_the_dependency_and_locks() {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/codec", "1.4.0", &[], &CODEC_FILES);
    world.publish("work/codec", "1.9.0", &[], &CODEC_FILES);
    world.publish("work/codec", "2.0.0-beta.1", &[], &CODEC_FILES);
    yank(&world, "work/codec", "1.9.0");
    let url = world.registry_url();
    let original = format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[registries]\nlocal = \"{url}\"\n"
    );
    world.write("project/Actus.toml", &original);
    world.write("project/src/main.act", "verb main() -> Int { return 0; }\n");
    let add = world.actus(&["add", "work/codec", "--registry", "local"]);
    assert!(add.status.success(), "{}", stderr(&add));
    let expected_line =
        "codec = { package = \"work/codec\", version = \"^1.4.0\", registry = \"local\" }";
    assert_eq!(manifest_text(&world), format!("{original}\n[dependencies]\n{expected_line}\n"));
    assert!(world.lock_text().contains("version = \"1.4.0\""), "{}", world.lock_text());
    let duplicate = world.actus(&["add", "work/codec", "--registry", "local"]);
    assert!(!duplicate.status.success());
    assert!(
        stderr(&duplicate).contains("already has a dependency `codec`"),
        "{}",
        stderr(&duplicate)
    );
}

/// REQ-PKG-0042
#[test]
fn add_takes_a_requirement_and_a_local_name_and_extends_an_existing_table() {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    world.publish("work/codec", "1.4.0", &[], &CODEC_FILES);
    world.publish("work/wire", "1.0.0", &[("codec", "work/codec", "^1.0")], &WIRE_FILES);
    world.write_project(&[("wire", "work/wire", "^1.0")], "verb main() -> Int { return 0; }\n");
    let before = manifest_text(&world);
    let add = world.actus(&["add", "work/codec@=1.0.0", "--as", "coder", "--registry", "local"]);
    assert!(add.status.success(), "{}", stderr(&add));
    let line = "coder = { package = \"work/codec\", version = \"=1.0.0\", registry = \"local\" }";
    assert_eq!(manifest_text(&world), format!("{}{line}\n", before));
    let bad = world.actus(&["add", "work/codec", "--as", "1coder", "--registry", "local"]);
    assert!(!bad.status.success());
    assert!(stderr(&bad).contains("not a valid module name"), "{}", stderr(&bad));
}

/// REQ-PKG-0042
#[test]
fn a_failed_add_leaves_the_manifest_as_it_was() {
    let world = World::new();
    world.publish("work/codec", "1.0.0", &[], &CODEC_FILES);
    world.write_project(&[], "verb main() -> Int { return 0; }\n");
    let before = manifest_text(&world);
    let add = world.actus(&["add", "work/nothing", "--registry", "local"]);
    assert!(!add.status.success());
    assert_eq!(manifest_text(&world), before);
    // The requirement is given, so the manifest is written; the lockfile then
    // fails (the registry does not serve the package) and the write is undone.
    let given = world.actus(&["add", "work/nothing@^1", "--registry", "local"]);
    assert!(!given.status.success());
    assert_eq!(manifest_text(&world), before);
    assert!(!world.project().join("Actus.lock").exists());
    let unknown = world.actus(&["add", "work/codec", "--registry", "elsewhere"]);
    assert!(!unknown.status.success());
    assert!(
        stderr(&unknown).contains("registry `elsewhere` is not declared"),
        "{}",
        stderr(&unknown)
    );
    assert_eq!(manifest_text(&world), before);
}

/// REQ-PKG-0043, REQ-PKG-0044
#[test]
fn a_vendored_project_builds_with_no_registry_and_an_empty_cache() {
    let world = world_with_wire();
    lock(&world);
    let vendor = world.actus(&["vendor"]);
    assert!(vendor.status.success(), "{}", stderr(&vendor));
    for archive in ["work/codec/1.0.0.tar", "work/wire/1.0.0.tar"] {
        assert!(world.project().join("vendor").join(archive).is_file(), "{archive}");
    }
    assert!(manifest_text(&world).contains("[vendor]\ndirectory = \"vendor\"\n"));
    let kept = world.actus(&["vendor", "--offline"]);
    assert!(kept.status.success(), "the archives are already there: {}", stderr(&kept));
    fs::remove_dir_all(world.project().join("vendor")).expect("remove the archives");
    let offline = world.actus(&["vendor", "--offline"]);
    assert!(!offline.status.success(), "the archives are not there and cannot be downloaded");
    assert!(stderr(&offline).contains("--offline does not allow it"), "{}", stderr(&offline));
    assert!(world.actus(&["vendor"]).status.success(), "this puts the archives back");
    fs::remove_dir_all(world.root.join("registry")).expect("remove the registry");
    let run = world.actus(&["run"]);
    assert_eq!(run.status.code(), Some(42), "{}", stderr(&run));
    let again = world.actus(&["vendor"]);
    assert!(again.status.success(), "{}", stderr(&again));
    assert!(stdout(&again).contains("(2 already there)"), "{}", stdout(&again));
}

/// REQ-PKG-0044
#[test]
fn a_vendored_archive_that_is_not_the_one_locked_is_rejected() {
    let world = world_with_wire();
    lock(&world);
    assert!(world.actus(&["vendor"]).status.success());
    world.write("project/vendor/work/wire/1.0.0.tar", "not the archive");
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    let message = stderr(&check);
    assert!(message.contains("vendored archive of work/wire 1.0.0"), "{message}");
    assert!(message.contains("expected `sha256:"), "{message}");
    assert!(!world.root.join("home/cache/registry").exists(), "nothing is cached");
}

/// REQ-PKG-0043
#[test]
fn vendor_needs_a_lockfile_that_matches_the_manifest() {
    let world = world_with_wire();
    let missing = world.actus(&["vendor"]);
    assert!(!missing.status.success());
    lock(&world);
    world.write_project(&[("wire", "work/wire", "^2.0")], MAIN);
    let stale = world.actus(&["vendor"]);
    assert!(!stale.status.success());
    assert!(stderr(&stale).contains("Actus.lock is out of date"), "{}", stderr(&stale));
    assert!(!world.project().join("vendor").exists());
}

/// REQ-PKG-0044
#[test]
fn vendor_refuses_another_directory_than_the_manifest_names() {
    let world = world_with_wire();
    lock(&world);
    assert!(world.actus(&["vendor", "first"]).status.success());
    let other = world.actus(&["vendor", "second"]);
    assert!(!other.status.success());
    assert!(stderr(&other).contains("names the vendor directory `first`"), "{}", stderr(&other));
}

/// REQ-PKG-0045
#[test]
fn offline_reads_file_registries_and_refuses_the_network() {
    let world = world_with_wire();
    let lock = world.actus(&["lock", "--offline"]);
    assert!(lock.status.success(), "a file registry is not the network: {}", stderr(&lock));
    let manifest = manifest_text(&world).replace(&world.registry_url(), "https://registry.invalid");
    world.write("project/Actus.toml", &manifest);
    let refused = world.actus(&["lock", "--offline"]);
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("--offline does not allow reading a registry over the network"),
        "{}",
        stderr(&refused)
    );
    let add = world.actus(&["add", "work/codec", "--registry", "local", "--offline"]);
    assert!(stderr(&add).contains("--offline does not allow"), "{}", stderr(&add));
}

/// REQ-PKG-0045
#[test]
fn offline_builds_use_the_cache_and_download_nothing() {
    let world = world_with_wire();
    lock(&world);
    let cold = world.actus(&["check", "--offline"]);
    assert!(!cold.status.success());
    assert!(stderr(&cold).contains("--offline does not allow downloading"), "{}", stderr(&cold));
    assert!(!world.root.join("home/cache/registry").exists(), "nothing was downloaded");
    for command in ["check", "build", "run", "test"] {
        let output = world.actus(&[command, "--offline"]);
        assert!(!output.status.success(), "{command} cannot find the packages");
        assert!(stderr(&output).contains("--offline"), "{command}: {}", stderr(&output));
    }
    assert_eq!(world.actus(&["run"]).status.code(), Some(42), "this fills the cache");
    let warm = world.actus(&["check", "--offline"]);
    assert!(warm.status.success(), "{}", stderr(&warm));
    assert_eq!(world.actus(&["run", "--offline"]).status.code(), Some(42));
}

/// REQ-PKG-0045
#[test]
fn offline_is_a_known_option_of_the_commands_and_listed_in_their_help() {
    let world = world_with_wire();
    for command in ["check", "build", "run", "test", "lock", "add", "vendor"] {
        let help = world.actus(&[command, "--help"]);
        assert!(help.status.success(), "{command}");
        assert!(stdout(&help).contains("--offline"), "{command}: {}", stdout(&help));
    }
    let twice = world.actus(&["check", "--offline", "--offline"]);
    assert_eq!(twice.status.code(), Some(2));
    assert!(stderr(&twice).contains("duplicate `--offline`"), "{}", stderr(&twice));
    let lock_help = stdout(&world.actus(&["lock", "--help"]));
    assert!(lock_help.contains("--upgrade") && lock_help.contains("--check"), "{lock_help}");
}

/// REQ-PKG-0046
#[test]
fn an_explicit_lock_says_when_it_moves_away_from_a_yanked_version() {
    let world = world_with_wire();
    lock(&world);
    world.publish("work/wire", "1.0.1", &[("codec", "work/codec", "^1.0")], &WIRE_FILES);
    let quiet = world.actus(&["lock"]);
    assert!(!stdout(&quiet).contains("was yanked"), "{}", stdout(&quiet));
    assert!(world.lock_text().contains("version = \"1.0.0\""), "a new version moves nothing");
    yank(&world, "work/wire", "1.0.0");
    let moved = world.actus(&["lock"]);
    assert!(moved.status.success(), "{}", stderr(&moved));
    assert!(
        stdout(&moved).contains("work/wire 1.0.0 was yanked; selected 1.0.1"),
        "{}",
        stdout(&moved)
    );
    assert!(world.lock_text().contains("version = \"1.0.1\""), "{}", world.lock_text());
    let again = world.actus(&["lock"]);
    assert!(!stdout(&again).contains("was yanked"), "{}", stdout(&again));
}
