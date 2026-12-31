use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::{Version, VersionConstraint};
use actus::packages::archive::{create_package_archive, verify_archive_checksum};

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
        let root = std::env::temp_dir().join(format!("actus-package-{stamp}"));
        fs::create_dir_all(&root).expect("create fixture root");
        Self { root }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create parent");
        fs::write(path, contents).expect("write fixture file");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn resolves_basic_semver_constraints() {
    let version = Version::parse("1.4.2").expect("parse version");
    assert!(VersionConstraint::parse("=1.4.2").unwrap().matches(&version));
    assert!(VersionConstraint::parse("^1.2.0").unwrap().matches(&version));
    assert!(VersionConstraint::parse(">=1.4.0").unwrap().matches(&version));
    assert!(!VersionConstraint::parse("^2.0.0").unwrap().matches(&version));
}

#[test]
fn rejects_invalid_semver_constraints() {
    assert!(VersionConstraint::parse("^1.0.0.0").is_err());
    assert!(VersionConstraint::parse("^1.0.0+build").is_err());
}

#[test]
fn creates_deterministic_archive_without_build_outputs() {
    let fixture = Fixture::new();
    fixture.write("Actus.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n");
    fixture.write("src/main.act", "verb main() -> Int { return 0; }\n");
    fixture.write("capsula/debug/host/object.o", "generated");
    fixture.write(".git/config", "metadata");
    let output = fixture.root.join("demo.actus");
    let archive = create_package_archive(&fixture.root, &output).expect("create archive");
    assert_eq!(archive.files, vec!["Actus.toml", "src/main.act"]);
    verify_archive_checksum(&output, &archive.checksum).expect("checksum validates");
}

#[test]
fn archive_checksum_detects_tampering() {
    let fixture = Fixture::new();
    fixture.write("src/main.act", "verb main() -> Int { return 0; }\n");
    let output = fixture.root.join("demo.actus");
    let archive = create_package_archive(&fixture.root, &output).expect("create archive");
    fs::write(&output, b"tampered").expect("tamper archive");
    assert!(verify_archive_checksum(&output, &archive.checksum).is_err());
}

/// REQ-PKG-0067
#[test]
fn the_archive_holds_only_the_manifest_the_source_root_and_the_readme_and_license_files() {
    let fixture = Fixture::new();
    fixture.write("Actus.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n");
    fixture.write("src/lib.act", "open demo;\n");
    fixture.write("src/demo/demo.act", "open ops;\n");
    fixture.write("src/demo/tests/ops.act", "meta test\nverb ok() -> Int { return 0; }\n");
    fixture.write("README.md", "readme");
    fixture.write("LICENSE-MIT", "license");
    fixture.write("Actus.lock", "local lockfile");
    fixture.write("stray.txt", "stray");
    fixture.write(".editorconfig", "editor");
    fixture.write("tests/api.act", "project tests are not archived");
    fixture.write("docs/notes.md", "notes");
    fixture.write("target/out.o", "build output");
    fixture.write("notREADME", "the name must start with README");
    let output = fixture.root.join("demo.actus");
    let first = create_package_archive(&fixture.root, &output).expect("create archive");
    assert_eq!(
        first.files,
        [
            "Actus.toml",
            "LICENSE-MIT",
            "README.md",
            "src/demo/demo.act",
            "src/demo/tests/ops.act",
            "src/lib.act"
        ]
    );
    let second = create_package_archive(&fixture.root, &output).expect("create archive again");
    assert_eq!(first.checksum, second.checksum, "the archive is deterministic");
}

/// REQ-PKG-0067
#[test]
fn the_archive_follows_the_source_root_of_the_manifest() {
    let fixture = Fixture::new();
    fixture.write(
        "Actus.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nsource_root = \"code\"\n",
    );
    fixture.write("code/lib.act", "open demo;\n");
    fixture.write("src/old.act", "not the source root");
    let output = fixture.root.join("demo.actus");
    let archive = create_package_archive(&fixture.root, &output).expect("create archive");
    assert_eq!(archive.files, ["Actus.toml", "code/lib.act"]);
}
