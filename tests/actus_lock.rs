#[path = "support/file_url.rs"]
mod file_url;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::{ActusLock, LockedPackage, generate_resolved_lock, sync_resolved_lock};
use actus::packages::registry::ReaderIndexSource;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let stamp = unique_suffix();
        let root = std::env::temp_dir().join(format!("actus-lock-{stamp}"));
        fs::create_dir_all(&root).expect("create fixture root");
        Self { root }
    }

    fn manifest(&self, dependencies: &str) -> PathBuf {
        let path = self.root.join("Actus.toml");
        fs::write(
            &path,
            format!(
                "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n\n[dependencies]\n{dependencies}"
            ),
        )
        .expect("write manifest");
        path
    }

    /// A manifest whose dependencies come from the `local` registry at `url`.
    fn manifest_with_registry(&self, url: &str, dependencies: &str) -> PathBuf {
        let path = self.root.join("Actus.toml");
        fs::write(
            &path,
            format!(
                "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n\n[registries]\nlocal = \"{url}\"\n\n[dependencies]\n{dependencies}"
            ),
        )
        .expect("write manifest");
        path
    }

    /// A registry that is a directory (`file://`): `config.json` and one index
    /// line for each `(package, version)`. Returns its base URL.
    fn registry(&self, packages: &[(&str, &str)]) -> String {
        let root = self.root.join("registry");
        let url = file_url::file_url(&root);
        fs::create_dir_all(root.join("index")).expect("create the index");
        fs::write(
            root.join("config.json"),
            format!("{{\"dl\":\"{url}/archives/{{owner}}/{{name}}/{{version}}.tar\"}}"),
        )
        .expect("write config.json");
        let checksum = format!("sha256:{}", "0".repeat(64));
        for (package, version) in packages {
            let line = format!(
                "{{\"name\":\"{package}\",\"version\":\"{version}\",\"sha256\":\"{checksum}\",\"compiler\":\"0.3.0\",\"runtime\":\"core\"}}\n"
            );
            let file = root.join("index").join(package);
            fs::create_dir_all(file.parent().expect("owner directory")).expect("create owner");
            fs::write(file, line).expect("write the index");
        }
        url
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn serializes_packages_in_deterministic_order() {
    let lock = ActusLock::from_packages(vec![
        LockedPackage {
            name: "zeta".to_owned(),
            version: "1.0.0".to_owned(),
            source: Some("registry".to_owned()),
            path: None,
            checksum: None,
        },
        LockedPackage {
            name: "alpha".to_owned(),
            version: "2.0.0".to_owned(),
            source: Some("registry".to_owned()),
            path: None,
            checksum: Some("abc".to_owned()),
        },
    ]);
    assert_eq!(lock.runtime, actus::configuration::RuntimeProfile::Core);
    assert_eq!(lock.source_limits, actus::configuration::SourceLimitMode::Enabled);
    assert!(lock.runtime_version.is_none());
    assert!(lock.runtime_checksum.is_none());
    let serialized = lock.serialize().expect("lockfile should serialize");
    assert!(!serialized.contains("source_limits = \"enabled\""));
    assert!(
        serialized.find("name = \"alpha\"").unwrap() < serialized.find("name = \"zeta\"").unwrap()
    );
    assert_eq!(serialized, lock.serialize().expect("serialization is deterministic"));
}

#[test]
fn generates_and_validates_lockfile_against_manifest_dependencies() {
    let fixture = Fixture::new();
    let url = fixture.registry(&[("owner/zeta", "1.0.0"), ("owner/alpha", "2.0.0")]);
    let manifest = fixture.manifest_with_registry(
        &url,
        concat!(
            "zeta = { package = \"owner/zeta\", version = \"1.0.0\", registry = \"local\" }\n",
            "alpha = { package = \"owner/alpha\", version = \"2.0.0\", registry = \"local\" }\n",
        ),
    );
    let lock =
        generate_resolved_lock(&manifest, &ReaderIndexSource).expect("lockfile should generate");
    lock.validate_against_manifest(&manifest).expect("generated lockfile should validate");
    let path =
        sync_resolved_lock(&manifest, &ReaderIndexSource).expect("lockfile should be written");
    assert_eq!(path, fixture.root.join("Actus.lock"));
    let source = fs::read_to_string(path).expect("read generated lockfile");
    assert_eq!(ActusLock::parse(&source).expect("parse generated lockfile"), lock);
}

#[test]
fn lockfile_records_runtime_profile() {
    let fixture = Fixture::new();
    let manifest = fixture.root.join("Actus.toml");
    fs::write(
        &manifest,
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nsource_limits = \"limitless\"\n\n[build]\nruntime = \"std\"\n",
    )
    .expect("write manifest");

    let lock = ActusLock::generate_from_manifest(&manifest).expect("lockfile should generate");
    assert_eq!(lock.runtime, actus::configuration::RuntimeProfile::Std);
    assert_eq!(lock.source_limits, actus::configuration::SourceLimitMode::Limitless);
    assert!(lock.runtime_version.is_some());
    assert!(lock.runtime_checksum.is_some());
    let serialized = lock.serialize().expect("lockfile should serialize");
    assert!(serialized.contains("runtime = \"std\""));
    assert!(serialized.contains("source_limits = \"limitless\""));
    assert!(serialized.contains("runtime_version = \"0.1.0\""));
}

#[test]
fn rejects_lockfile_that_does_not_match_manifest() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest("alpha = { package = \"owner/alpha\", version = \"2.0.0\" }\n");
    let stale = ActusLock::from_packages(vec![LockedPackage {
        name: "alpha".to_owned(),
        version: "1.0.0".to_owned(),
        source: Some("registry".to_owned()),
        path: None,
        checksum: None,
    }]);
    stale.validate_against_manifest(&manifest).expect_err("stale lockfile must fail");
    assert!(
        stale
            .validate_against_manifest(&manifest)
            .expect_err("stale lockfile must fail")
            .to_string()
            .contains("Actus.lock is out of date")
    );
}

#[test]
fn a_stale_lockfile_is_described_in_a_sentence() {
    let fixture = Fixture::new();
    let manifest = fixture.manifest("alpha = { package = \"owner/alpha\", version = \"2.0.0\" }\n");
    let stale = ActusLock::from_packages(vec![LockedPackage {
        name: "alpha".to_owned(),
        version: "1.0.0".to_owned(),
        source: Some("registry".to_owned()),
        path: None,
        checksum: None,
    }]);
    let message = stale
        .validate_against_manifest(&manifest)
        .expect_err("stale lockfile must fail")
        .to_string();
    assert_eq!(
        message,
        "Actus.lock is out of date: it does not match the dependencies in Actus.toml; run `actus lock` to update it"
    );
}
