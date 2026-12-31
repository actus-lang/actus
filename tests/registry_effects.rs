//! ADR-0139 rules R14 and R15 end to end: the effect set of an index line and
//! of the package, and the allow-list of a dependency. Registries are
//! temporary directories read through `file://`; no test touches the network.

#[path = "support/file_url.rs"]
mod file_url;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::ast::Effect;
use actus::configuration::{
    PackageName, RootRequirement, RuntimeProfile, Version, VersionConstraint,
};
use actus::packages::archive::create_package_archive;
use actus::packages::integrity::sha256_checksum;
use actus::packages::registry::{
    AllowedEffects, IndexEntry, IndexError, IndexSource, ResolveErrorKind,
    resolve_with_allowed_effects,
};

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

/// Locks the project of `world` and asserts that it worked.
fn lock(world: &World) {
    let lock = world.actus(&["lock"]);
    assert!(lock.status.success(), "{}", stderr(&lock));
}

/// Sets the effects the index line of `version` of `package` claims.
fn claim(world: &World, package: &str, version: &str, effects: &[&str]) {
    let path = world.root.join(format!("registry/index/{package}"));
    let text = fs::read_to_string(&path).expect("read the index");
    let list = effects.iter().map(|effect| format!("\"{effect}\"")).collect::<Vec<_>>().join(",");
    let claimed = text
        .lines()
        .map(|line| {
            if line.contains(&format!("\"version\":\"{version}\"")) {
                line.replacen('{', &format!("{{\"effects\":[{list}],"), 1)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(path, format!("{claimed}\n")).expect("write the index");
}

const NET_FILES: [(&str, &str); 1] = [(
    "src/net/net.act",
    "meta effect(\"network\")\nopen verb fetch() -> Int { return 0; }\nopen verb size() -> Int { return 1; }\n",
)];

const PURE_FILES: [(&str, &str); 1] =
    [("src/net/net.act", "open verb fetch() -> Int { return 0; }\n")];

const NET_MAIN: &str = "verb main() -> Int { return 0; }\n";

/// A world whose project depends on `work/net`, whose files and index claim
/// are given, with `extra` written after the version requirement.
fn world_with_net(files: &[(&str, &str)], claimed: &[&str], extra: &str) -> World {
    let world = World::new();
    world.publish("work/net", "1.0.0", &[], files);
    claim(&world, "work/net", "1.0.0", claimed);
    let manifest = format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[registries]\nlocal = \"{}\"\n\n[dependencies]\nnet = {{ package = \"work/net\", version = \"^1.0\", registry = \"local\"{extra} }}\n",
        world.registry_url()
    );
    world.write("project/Actus.toml", &manifest);
    world.write("project/src/main.act", NET_MAIN);
    world
}

fn stderr_of(output: &Output) -> String {
    stderr(output)
}

/// REQ-EFF-0002
#[test]
fn a_version_with_effects_the_list_does_not_name_is_rejected_by_the_lock() {
    let world = world_with_net(&NET_FILES, &["network"], ", effects = [\"allocation\"]");
    let lock = world.actus(&["lock"]);
    assert!(!lock.status.success());
    let message = stderr_of(&lock);
    assert!(message.contains("work/net"), "{message}");
    assert!(message.contains("1.0.0"), "{message}");
    assert!(message.contains("does not allow: network (allowed: allocation)"), "{message}");
    assert!(message.contains("root -> net"), "{message}");
    assert!(!world.project().join("Actus.lock").exists(), "nothing was written");
}

/// REQ-EFF-0002
#[test]
fn a_list_that_names_the_effects_and_a_dependency_without_a_list_are_accepted() {
    let listed = world_with_net(&NET_FILES, &["network"], ", effects = [\"network\", \"clock\"]");
    let lock = listed.actus(&["lock"]);
    assert!(lock.status.success(), "{}", stderr_of(&lock));
    assert!(listed.lock_text().contains("effects = [\"network\"]"), "{}", listed.lock_text());
    let unlisted = world_with_net(&NET_FILES, &["network"], "");
    assert!(unlisted.actus(&["lock"]).status.success(), "no list allows any effect");
    let pure = world_with_net(&PURE_FILES, &[], ", effects = []");
    let lock = pure.actus(&["lock"]);
    assert!(
        lock.status.success(),
        "an empty list allows a package with no effects: {}",
        stderr_of(&lock)
    );
    assert!(!pure.lock_text().contains("effects"), "no effects, no line: {}", pure.lock_text());
    let refused = world_with_net(&NET_FILES, &["network"], ", effects = []");
    assert!(!refused.actus(&["lock"]).status.success(), "an empty list allows nothing");
}

/// REQ-EFF-0003
#[test]
fn the_build_catches_an_index_that_claims_fewer_effects_than_the_package_performs() {
    let world = world_with_net(&NET_FILES, &[], "");
    lock(&world);
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    let message = stderr_of(&check);
    assert!(
        message.contains(
            "the registry says work/net 1.0.0 performs [], but the package performs [network]"
        ),
        "{message}"
    );
}

/// REQ-EFF-0003
#[test]
fn the_build_catches_an_index_that_claims_more_effects_than_the_package_performs() {
    let world = world_with_net(&PURE_FILES, &["network"], "");
    lock(&world);
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    assert!(
        stderr_of(&check).contains(
            "the registry says work/net 1.0.0 performs [network], but the package performs []"
        ),
        "{}",
        stderr_of(&check)
    );
}

/// REQ-EFF-0003
#[test]
fn the_build_applies_the_allow_list_to_what_the_package_performs() {
    let world = world_with_net(&NET_FILES, &["network"], ", effects = [\"network\"]");
    lock(&world);
    assert!(world.actus(&["check"]).status.success(), "the lock and the package agree");
    let manifest = fs::read_to_string(world.project().join("Actus.toml")).expect("manifest");
    world.write("project/Actus.toml", &manifest.replace("[\"network\"]", "[\"allocation\"]"));
    let check = world.actus(&["check"]);
    assert!(!check.status.success());
    assert!(
        stderr_of(&check).contains(
            "work/net 1.0.0 performs effects that dependency `net` does not allow: network"
        ),
        "{}",
        stderr_of(&check)
    );
}

/// The index of one package whose versions have the given effects.
struct Versions(Vec<(&'static str, Vec<Effect>)>);

impl IndexSource for Versions {
    fn versions(
        &self,
        _registry_url: &str,
        package: &PackageName,
    ) -> Result<Vec<IndexEntry>, IndexError> {
        Ok(self
            .0
            .iter()
            .map(|(version, effects)| IndexEntry {
                package: package.clone(),
                version: Version::parse(version).expect("a version"),
                checksum: format!("sha256:{}", "0".repeat(64)),
                dependencies: Vec::new(),
                compiler: Version::parse("0.3.0").expect("a version"),
                runtime: RuntimeProfile::Core,
                effects: effects.clone(),
                interface_hash: None,
                yanked: false,
            })
            .collect())
    }
}

fn requirement(via: &[&str], local: &str) -> RootRequirement {
    RootRequirement {
        via: via.iter().map(|name| (*name).to_owned()).collect(),
        local_name: local.to_owned(),
        package: PackageName::parse("work/net").expect("a package name"),
        requirement: VersionConstraint::parse("^1").expect("a requirement"),
        registry_url: "https://registry.test".to_owned(),
    }
}

/// REQ-EFF-0002
#[test]
fn resolution_checks_the_selected_version_against_the_list_of_its_dependency() {
    let source = Versions(vec![
        ("1.0.0", vec![Effect::Clock]),
        ("1.1.0", vec![Effect::Clock, Effect::Network]),
    ]);
    let mut allowed = AllowedEffects::none();
    allowed.allow(Vec::new(), "net".to_owned(), vec![Effect::Clock]);
    let roots = [requirement(&[], "net")];
    let graph =
        resolve_with_allowed_effects(&roots, &allowed, &source).expect("1.0.0 is within the list");
    assert_eq!(graph.packages[0].entry.version.to_string(), "1.0.0");
    let newer = [RootRequirement {
        requirement: VersionConstraint::parse("^1.1").expect("req"),
        ..roots[0].clone()
    }];
    let error = resolve_with_allowed_effects(&newer, &allowed, &source)
        .expect_err("1.1.0 uses the network");
    assert_eq!(error.kind(), ResolveErrorKind::EffectNotAllowed);
    assert!(
        error.to_string().contains("work/net") && error.to_string().contains("1.1.0"),
        "{error}"
    );
    assert!(error.to_string().contains("network"), "{error}");
    let other = [requirement(&["board"], "net")];
    assert!(
        resolve_with_allowed_effects(&[newer[0].clone(), other[0].clone()], &allowed, &source)
            .is_err(),
        "the list of the root dependency applies to the root dependency"
    );
    let board_only = [RootRequirement { via: vec!["board".to_owned()], ..newer[0].clone() }];
    assert!(
        resolve_with_allowed_effects(&board_only, &allowed, &source).is_ok(),
        "a dependency of a path package has its own list"
    );
}
