//! ADR-0009 lockfile version and checksums: every checksum is sha256 in the
//! form `sha256:<hex>`, and a lockfile of another version is out of date.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::ActusLock;
use actus::packages::archive::{create_package_archive, verify_archive_checksum};
use actus::packages::integrity::{ChecksumHasher, is_sha256_checksum, sha256_checksum};
use actus::packages::registry::{LocalRegistry, PackageIndex, PackageRecord, TrustPolicy};

const EMPTY_SHA256: &str =
    "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const ABC_SHA256: &str = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const LONG_SHA256: &str = "sha256:248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1";

/// A temporary directory that is unique in this test process.
fn directory(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-sha256-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create directory");
    root
}

/// An application with a path dependency `foo`.
fn project(label: &str) -> PathBuf {
    let root = directory(label);
    fs::create_dir_all(root.join("app/src")).expect("create app");
    fs::create_dir_all(root.join("foo/src")).expect("create foo");
    fs::write(
        root.join("app/Actus.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[dependencies]\nfoo = { path = \"../foo\" }\n",
    )
    .expect("write app manifest");
    fs::write(root.join("app/src/main.act"), "verb main() {\n}\n").expect("write entry");
    fs::write(
        root.join("foo/Actus.toml"),
        "[package]\nname = \"foo\"\nversion = \"0.1.0\"\nkind = \"library\"\n",
    )
    .expect("write foo manifest");
    fs::write(root.join("foo/src/lib.act"), "open foo;\n").expect("write foo root file");
    fs::write(root.join("foo/src/foo.act"), "verb answer() -> Int { return 42; }\n")
        .expect("write foo source");
    root
}

fn run(directory: &Path, arguments: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(directory)
        .output()
        .expect("run actus");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

/// REQ-PKG-0001
#[test]
fn sha256_of_the_published_test_vectors() {
    assert_eq!(sha256_checksum(b""), EMPTY_SHA256);
    assert_eq!(sha256_checksum(b"abc"), ABC_SHA256);
    assert_eq!(
        sha256_checksum(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        LONG_SHA256
    );
}

/// REQ-PKG-0001
#[test]
fn incremental_hashing_equals_hashing_the_whole_input() {
    let mut hasher = ChecksumHasher::new();
    hasher.update(b"a");
    hasher.update(b"bc");
    assert_eq!(hasher.finish(), ABC_SHA256);
}

/// REQ-PKG-0001
#[test]
fn only_the_written_form_is_a_sha256_checksum() {
    assert!(is_sha256_checksum(ABC_SHA256));
    assert!(!is_sha256_checksum("cbf29ce484222325"));
    assert!(!is_sha256_checksum(&ABC_SHA256.to_uppercase()));
    assert!(!is_sha256_checksum(&ABC_SHA256["sha256:".len()..]));
    assert!(!is_sha256_checksum(&ABC_SHA256[..ABC_SHA256.len() - 1]));
}

/// REQ-PKG-0001, REQ-PKG-0002
#[test]
fn actus_lock_writes_version_4_and_sha256_checksums() {
    let root = project("lock");
    let (success, stderr) = run(&root.join("app"), &["lock"]);
    assert!(success, "{stderr}");
    let text = fs::read_to_string(root.join("app/Actus.lock")).expect("read lockfile");
    assert!(text.contains("lockfile_version = 4\n"), "{text}");
    let lock = ActusLock::parse(&text).expect("parse lockfile");
    let foo = lock.packages.iter().find(|package| package.name == "foo").expect("foo entry");
    let checksum = foo.checksum.as_deref().expect("foo checksum");
    assert!(is_sha256_checksum(checksum), "{checksum}");
    let (success, stderr) = run(&root.join("app"), &["lock", "--check"]);
    assert!(success, "{stderr}");
}

/// REQ-PKG-0002
#[test]
fn version_3_lockfile_is_out_of_date_with_the_found_version() {
    let root = project("version-3");
    fs::write(root.join("app/Actus.lock"), "lockfile_version = 3\nruntime = \"core\"\n")
        .expect("write lockfile");
    let (success, stderr) = run(&root.join("app"), &["check"]);
    assert!(!success, "{stderr}");
    assert!(
        stderr.contains(
            "Actus.lock: error[E1800]: Actus.lock is out of date: it has lockfile version 3, expected 4; run `actus lock` to update it"
        ),
        "{stderr}"
    );
}

/// REQ-PKG-0002
#[test]
fn a_lockfile_of_any_other_version_is_out_of_date_before_its_fields_are_read() {
    for found in [0, 1, 2, 5] {
        let source = format!("lockfile_version = {found}\n");
        let message = ActusLock::parse(&source).expect_err("other version").to_string();
        assert_eq!(
            message,
            format!(
                "Actus.lock is out of date: it has lockfile version {found}, expected 4; run `actus lock` to update it"
            )
        );
    }
}

/// REQ-PKG-0002
#[test]
fn actus_lock_replaces_a_version_3_lockfile() {
    let root = project("replace");
    fs::write(root.join("app/Actus.lock"), "lockfile_version = 3\nruntime = \"core\"\n")
        .expect("write lockfile");
    let (success, stderr) = run(&root.join("app"), &["lock"]);
    assert!(success, "{stderr}");
    let text = fs::read_to_string(root.join("app/Actus.lock")).expect("read lockfile");
    assert!(text.contains("lockfile_version = 4\n"), "{text}");
}

/// REQ-PKG-0001
#[test]
fn a_lockfile_checksum_of_another_form_is_out_of_date() {
    let root = project("fnv");
    let (success, stderr) = run(&root.join("app"), &["lock"]);
    assert!(success, "{stderr}");
    let text = fs::read_to_string(root.join("app/Actus.lock")).expect("read lockfile");
    let checksum = text
        .lines()
        .find_map(|line| line.strip_prefix("checksum = \"")?.strip_suffix('"'))
        .expect("checksum line")
        .to_owned();
    fs::write(root.join("app/Actus.lock"), text.replace(&checksum, "cbf29ce484222325"))
        .expect("write lockfile");
    let (success, stderr) = run(&root.join("app"), &["lock", "--check"]);
    assert!(!success, "{stderr}");
    assert!(stderr.contains("error[E1800]: Actus.lock is out of date"), "{stderr}");
    assert!(stderr.contains("not of the form `sha256:<64 hex digits>`"), "{stderr}");
}

fn archive_fixture(label: &str) -> (PathBuf, PathBuf, String) {
    let root = directory(label);
    fs::create_dir_all(root.join("package/src")).expect("create package");
    fs::write(
        root.join("package/Actus.toml"),
        "[package]\nname = \"demo\"\nversion = \"1.2.3\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("package/src/main.act"), "verb main() -> Int { return 0; }\n")
        .expect("write source");
    let archive = create_package_archive(&root.join("package"), &root.join("demo.actus"))
        .expect("create archive");
    (root.clone(), root.join("demo.actus"), archive.checksum)
}

fn record(checksum: &str) -> PackageRecord {
    PackageRecord {
        name: "demo".to_owned(),
        version: "1.2.3".to_owned(),
        checksum: checksum.to_owned(),
        archive: "demo-1.2.3.actus".to_owned(),
    }
}

/// REQ-PKG-0001
#[test]
fn archive_checksum_is_sha256_of_the_archive_bytes() {
    let (_, archive, checksum) = archive_fixture("archive");
    assert!(is_sha256_checksum(&checksum), "{checksum}");
    assert_eq!(checksum, sha256_checksum(&fs::read(&archive).expect("read archive")));
    verify_archive_checksum(&archive, &checksum).expect("checksum validates");
}

/// REQ-PKG-0001
#[test]
fn trust_policy_rejects_a_tampered_archive() {
    let (root, archive, checksum) = archive_fixture("tampered");
    let mut bytes = fs::read(&archive).expect("read archive");
    bytes[0] ^= 1;
    fs::write(&archive, bytes).expect("tamper archive");
    let error = LocalRegistry::open(root.join("registry"))
        .publish(&archive, record(&checksum), &TrustPolicy::integrity_only())
        .expect_err("tampered archive must be rejected");
    assert!(error.to_string().contains("ArchiveChecksumMismatch"), "{error}");
}

/// REQ-PKG-0001
#[test]
fn trust_policy_rejects_a_checksum_of_another_form() {
    let (_, archive, _) = archive_fixture("other-form");
    let error = TrustPolicy::integrity_only()
        .verify_archive(&archive, "cbf29ce484222325")
        .expect_err("a checksum that is not sha256 must be rejected");
    assert!(error.to_string().contains("sha256:<64 hex digits>"), "{error}");
}

/// REQ-PKG-0001
#[test]
fn package_index_rejects_a_record_checksum_of_another_form() {
    let mut index = PackageIndex::default();
    let error = index.insert(record("cbf29ce484222325")).expect_err("record must be rejected");
    assert!(error.to_string().contains("InvalidChecksum"), "{error}");
}
