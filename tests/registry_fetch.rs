//! ADR-0139 rules R2 and R10: fetching archives into the cache. Registries are
//! temporary directories read through `file://`, or in-memory transports that
//! count their calls; no test touches the network.

#[path = "support/file_url.rs"]
mod file_url;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use actus::configuration::{PackageName, Version};
use actus::packages::archive::create_package_archive;
use actus::packages::integrity::sha256_checksum;
use actus::packages::registry::{
    ArchiveRequest, ExtractLimits, FetchError, FetchPackageError, FetchPackageErrorKind,
    PackageFetcher, RegistryReader, RegistryTransport, default_cache_root,
};

/// A change made to the extracted package of a cache entry.
type Tamper = fn(&Path);

const BASE: &str = "https://registry.test";
const TEMPLATE: &str = "https://registry.test/dl/{owner}/{name}/{version}.tar";

/// A directory removed when the test ends.
struct Directory(PathBuf);

impl Directory {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "actus-registry-fetch-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create directory");
        Self(path)
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, bytes).expect("write file");
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn package() -> PackageName {
    PackageName::parse("work/wire").expect("a package name")
}

fn version() -> Version {
    Version::parse("1.0.0").expect("a version")
}

/// The archive of a small package built by the packaging code, and its checksum.
fn built_archive() -> (Vec<u8>, String) {
    let source = Directory::new("source");
    source.write("Actus.toml", b"[package]\nname = \"wire\"\nversion = \"1.0.0\"\n");
    source.write("src/wire.act", b"verb frame() -> i32 { return 1; }\n");
    source.write("src/deep/inner.act", b"verb inner() -> i32 { return 2; }\n");
    let output = source.0.join("wire.tar");
    let archive = create_package_archive(&source.0, &output).expect("the archive is built");
    let bytes = fs::read(&output).expect("read the archive");
    assert_eq!(archive.checksum, sha256_checksum(&bytes));
    (bytes, archive.checksum)
}

/// An in-memory registry that counts every file it serves.
#[derive(Clone)]
struct MemoryRegistry {
    files: Arc<BTreeMap<String, Vec<u8>>>,
    calls: Arc<AtomicUsize>,
    /// Both writers must have downloaded before either goes on.
    rendezvous: Option<Arc<Barrier>>,
    downloads: Arc<AtomicUsize>,
}

impl MemoryRegistry {
    fn serving(archive: &[u8]) -> Self {
        let mut files = BTreeMap::new();
        files.insert(
            format!("{BASE}/config.json"),
            format!("{{\"dl\":\"{TEMPLATE}\"}}").into_bytes(),
        );
        files.insert(format!("{BASE}/dl/work/wire/1.0.0.tar"), archive.to_vec());
        Self {
            files: Arc::new(files),
            calls: Arc::new(AtomicUsize::new(0)),
            rendezvous: None,
            downloads: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn reader(&self) -> RegistryReader {
        RegistryReader::with_transport(BASE, Box::new(self.clone()))
    }
}

impl RegistryTransport for MemoryRegistry {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if url.ends_with(".tar")
            && let Some(barrier) = &self.rendezvous
            && self.downloads.fetch_add(1, Ordering::SeqCst) < 2
        {
            barrier.wait();
        }
        self.files.get(url).cloned().ok_or(FetchError::NotFound)
    }
}

fn request<'a>(
    package: &'a PackageName,
    version: &'a Version,
    checksum: &'a str,
) -> ArchiveRequest<'a> {
    ArchiveRequest { registry_url: BASE, package, version, checksum }
}

fn fetch(
    cache: &Path,
    registry: &MemoryRegistry,
    checksum: &str,
) -> Result<PathBuf, FetchPackageError> {
    let (package, version) = (package(), version());
    PackageFetcher::new(cache, false)
        .fetch(&request(&package, &version, checksum), &registry.reader())
}

fn entry_of(cache: &Path) -> PathBuf {
    let (package, version) = (package(), version());
    PackageFetcher::new(cache, false).entry_directory(&request(&package, &version, ""))
}

/// REQ-PKG-0025, REQ-PKG-0026
#[test]
fn an_archive_of_a_file_registry_is_fetched_and_extracted() {
    let (bytes, checksum) = built_archive();
    let registry = Directory::new("registry");
    registry.write(
        "config.json",
        format!(
            "{{\"dl\":\"{}/archives/{{owner}}/{{name}}/{{version}}.tar\"}}",
            file_url::file_url(&registry.0)
        )
        .as_bytes(),
    );
    registry.write("archives/work/wire/1.0.0.tar", &bytes);
    let base = file_url::file_url(&registry.0);
    let cache = Directory::new("cache");
    let (package, version) = (package(), version());
    let request = ArchiveRequest {
        registry_url: &base,
        package: &package,
        version: &version,
        checksum: &checksum,
    };
    let root = PackageFetcher::new(&cache.0, false)
        .fetch(&request, &RegistryReader::open(&base).expect("opens"))
        .expect("the archive is fetched");
    assert!(root.ends_with("1.0.0/package"), "{}", root.display());
    assert_eq!(
        fs::read(root.join("src/wire.act")).expect("file"),
        b"verb frame() -> i32 { return 1; }\n"
    );
    assert!(root.join("src/deep/inner.act").is_file());
    assert!(root.join("Actus.toml").is_file());
}

/// REQ-PKG-0026
#[test]
fn the_cache_entry_is_under_registry_key_owner_name_version_with_a_marker() {
    let (bytes, checksum) = built_archive();
    let cache = Directory::new("cache");
    let root = fetch(&cache.0, &MemoryRegistry::serving(&bytes), &checksum).expect("fetched");
    let entry = entry_of(&cache.0);
    assert_eq!(root, entry.join("package"));
    let relative = entry.strip_prefix(cache.0.join("registry")).expect("under registry/");
    let parts = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(&parts[1..], ["work", "wire", "1.0.0"]);
    let key = &parts[0];
    assert!(key.starts_with("registry.test-") && key.len() == "registry.test-".len() + 16, "{key}");
    let marker = fs::read_to_string(entry.join("marker.toml")).expect("marker");
    assert!(marker.contains(&checksum), "{marker}");
    assert!(marker.contains("content = \"sha256:"), "{marker}");
}

/// REQ-PKG-0026
#[test]
fn two_registries_on_one_host_have_two_directories() {
    let (package, version) = (package(), version());
    let dir_of = |url: &str| {
        let request = ArchiveRequest {
            registry_url: url,
            package: &package,
            version: &version,
            checksum: "",
        };
        PackageFetcher::new("/cache", false).entry_directory(&request)
    };
    assert_ne!(dir_of("https://x.test/a"), dir_of("https://x.test/b"));
    assert_eq!(dir_of("https://x.test/a"), dir_of("https://x.test/a/"));
    assert_ne!(dir_of("https://x.test"), dir_of("https://y.test"));
}

/// REQ-PKG-0025
#[test]
fn a_checksum_mismatch_is_rejected_and_nothing_is_cached() {
    let (bytes, checksum) = built_archive();
    let cache = Directory::new("cache");
    let wrong = sha256_checksum(b"another archive");
    let error = fetch(&cache.0, &MemoryRegistry::serving(&bytes), &wrong).expect_err("mismatch");
    assert_eq!(error.kind(), FetchPackageErrorKind::ChecksumMismatch);
    let message = error.to_string();
    assert!(message.contains("work/wire 1.0.0"), "{message}");
    assert!(message.contains(&wrong) && message.contains(&checksum), "{message}");
    assert!(!cache.0.join("registry").exists(), "nothing may be written");
}

/// REQ-PKG-0025
#[test]
fn an_archive_the_registry_does_not_serve_is_a_download_error() {
    let cache = Directory::new("cache");
    let registry = MemoryRegistry::serving(b"");
    let mut files = (*registry.files).clone();
    files.remove(&format!("{BASE}/dl/work/wire/1.0.0.tar"));
    let registry = MemoryRegistry { files: Arc::new(files), ..registry };
    let error = fetch(&cache.0, &registry, &sha256_checksum(b"")).expect_err("not served");
    assert_eq!(error.kind(), FetchPackageErrorKind::Download);
    assert!(error.to_string().contains("work/wire 1.0.0"), "{error}");
    assert!(error.to_string().contains("dl/work/wire/1.0.0.tar"), "{error}");
}

/// REQ-PKG-0029
#[test]
fn a_tampered_cache_entry_is_detected_and_left_in_place() {
    let (bytes, checksum) = built_archive();
    let registry = MemoryRegistry::serving(&bytes);
    let tampers: [(&str, Tamper); 5] = [
        ("changed file", |root| fs::write(root.join("src/wire.act"), b"changed").expect("write")),
        ("added file", |root| fs::write(root.join("extra.act"), b"x").expect("write")),
        ("removed file", |root| fs::remove_file(root.join("src/wire.act")).expect("remove")),
        ("added directory", |root| fs::create_dir(root.join("empty")).expect("mkdir")),
        ("marker removed", |root| {
            fs::remove_file(root.parent().expect("entry").join("marker.toml")).expect("remove");
        }),
    ];
    for (label, tamper) in tampers {
        let cache = Directory::new("cache");
        let root = fetch(&cache.0, &registry, &checksum).expect("fetched");
        tamper(&root);
        let error = fetch(&cache.0, &registry, &checksum).expect_err(label);
        assert_eq!(error.kind(), FetchPackageErrorKind::CorruptCache, "{label}");
        let message = error.to_string();
        assert!(message.contains("remove the directory"), "{label}: {message}");
        assert!(message.contains(&entry_of(&cache.0).display().to_string()), "{label}: {message}");
        assert!(entry_of(&cache.0).exists(), "{label}: nothing is deleted");
    }
}

/// REQ-PKG-0029
#[cfg(unix)]
#[test]
fn a_link_added_to_a_cache_entry_is_detected() {
    let (bytes, checksum) = built_archive();
    let registry = MemoryRegistry::serving(&bytes);
    let cache = Directory::new("cache");
    let root = fetch(&cache.0, &registry, &checksum).expect("fetched");
    std::os::unix::fs::symlink("/etc/passwd", root.join("link")).expect("symlink");
    let error = fetch(&cache.0, &registry, &checksum).expect_err("a link");
    assert_eq!(error.kind(), FetchPackageErrorKind::CorruptCache);
    assert!(error.to_string().contains("`link` is not a regular file"), "{error}");
}

/// REQ-PKG-0029
#[test]
fn an_entry_of_another_archive_is_not_used() {
    let (bytes, checksum) = built_archive();
    let registry = MemoryRegistry::serving(&bytes);
    let cache = Directory::new("cache");
    fetch(&cache.0, &registry, &checksum).expect("fetched");
    let other = sha256_checksum(b"the index changed");
    let error = fetch(&cache.0, &registry, &other).expect_err("another checksum");
    assert_eq!(error.kind(), FetchPackageErrorKind::CorruptCache);
    assert!(error.to_string().contains(&other), "{error}");
}

/// REQ-PKG-0032
#[test]
fn a_second_fetch_uses_the_cache_without_any_transport_call() {
    let (bytes, checksum) = built_archive();
    let registry = MemoryRegistry::serving(&bytes);
    let cache = Directory::new("cache");
    let first = fetch(&cache.0, &registry, &checksum).expect("fetched");
    assert_eq!(registry.calls(), 2, "config.json and the archive");
    let second = fetch(&cache.0, &registry, &checksum).expect("cached");
    assert_eq!(first, second);
    assert_eq!(registry.calls(), 2, "the second fetch calls no transport");
}

/// REQ-PKG-0030
#[test]
fn offline_uses_a_cached_entry_and_refuses_a_missing_one() {
    let (bytes, checksum) = built_archive();
    let registry = MemoryRegistry::serving(&bytes);
    let cache = Directory::new("cache");
    let (package, version) = (package(), version());
    let offline = PackageFetcher::new(&cache.0, true);
    let request = request(&package, &version, &checksum);
    let error = offline.fetch(&request, &registry.reader()).expect_err("not cached");
    assert_eq!(error.kind(), FetchPackageErrorKind::Offline);
    assert!(error.to_string().contains("work/wire 1.0.0"), "{error}");
    assert!(error.to_string().contains("--offline"), "{error}");
    assert_eq!(registry.calls(), 0);
    assert!(!cache.0.join("registry").exists());
    fetch(&cache.0, &registry, &checksum).expect("fetched online");
    let calls = registry.calls();
    let root = offline.fetch(&request, &registry.reader()).expect("cached entry is used");
    assert!(root.join("Actus.toml").is_file());
    assert_eq!(registry.calls(), calls);
}

/// REQ-PKG-0079, REQ-PKG-0030
#[test]
fn offline_refuses_an_https_archive_of_a_file_registry_without_the_network() {
    let (_, checksum) = built_archive();
    let registry = Directory::new("registry");
    registry.write(
        "config.json",
        b"{\"dl\":\"https://packages.example.invalid/{owner}/{name}/{version}.tar\"}",
    );
    let base = file_url::file_url(&registry.0);
    let cache = Directory::new("cache");
    let (package, version) = (package(), version());
    let request = ArchiveRequest {
        registry_url: &base,
        package: &package,
        version: &version,
        checksum: &checksum,
    };
    let error = PackageFetcher::new(&cache.0, true)
        .fetch(&request, &RegistryReader::open(&base).expect("opens"))
        .expect_err("an https archive is not read offline");
    assert_eq!(error.kind(), FetchPackageErrorKind::Offline);
    assert!(error.to_string().contains("--offline does not allow downloading"), "{error}");
    assert!(!cache.0.join("registry").exists());
}

/// REQ-PKG-0027
#[test]
fn two_writers_end_with_one_valid_entry() {
    let (bytes, checksum) = built_archive();
    let mut registry = MemoryRegistry::serving(&bytes);
    registry.rendezvous = Some(Arc::new(Barrier::new(2)));
    let cache = Directory::new("cache");
    let results = std::thread::scope(|scope| {
        let writers = (0..2)
            .map(|_| scope.spawn(|| fetch(&cache.0, &registry, &checksum)))
            .collect::<Vec<_>>();
        writers.into_iter().map(|writer| writer.join().expect("no panic")).collect::<Vec<_>>()
    });
    let roots = results.into_iter().map(|result| result.expect("both succeed")).collect::<Vec<_>>();
    assert_eq!(roots[0], roots[1]);
    assert_eq!(registry.calls(), 4, "both writers downloaded config.json and the archive");
    let parent = entry_of(&cache.0).parent().expect("parent").to_owned();
    let names = fs::read_dir(&parent)
        .expect("list")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(names, ["1.0.0"], "no temporary directory is left");
    fetch(&cache.0, &registry, &checksum).expect("the entry verifies");
}

/// REQ-PKG-0031
#[test]
fn the_default_cache_root_follows_the_installer() {
    use std::ffi::OsStr;
    let actus_home =
        default_cache_root(Some(OsStr::new("/opt/actus")), Some(OsStr::new("/home/u")), None);
    assert_eq!(actus_home, Some(PathBuf::from("/opt/actus/cache")));
    assert_eq!(default_cache_root(Some(OsStr::new("")), None, None), None);
    if cfg!(windows) {
        let local =
            default_cache_root(None, None, Some(OsStr::new("C:\\Users\\u\\AppData\\Local")));
        assert_eq!(
            local,
            Some(PathBuf::from("C:\\Users\\u\\AppData\\Local").join("Actus").join("cache"))
        );
    } else {
        let home = default_cache_root(None, Some(OsStr::new("/home/u")), None);
        assert_eq!(home, Some(PathBuf::from("/home/u/.actus/cache")));
        assert_eq!(default_cache_root(None, None, None), None);
    }
}

// --- unsafe archives -------------------------------------------------------

/// One tar entry in the format of the packaging writer, with the type flag,
/// name and link name chosen by the test.
fn raw_entry(name: &[u8], flag: u8, content: &[u8]) -> Vec<u8> {
    let mut header = [0_u8; 512];
    header[..name.len()].copy_from_slice(name);
    header[100..108].copy_from_slice(b"0000644\0");
    header[124..136].copy_from_slice(format!("{:011o} ", content.len()).as_bytes());
    header[156] = flag;
    if flag == b'1' || flag == b'2' {
        header[157..164].copy_from_slice(b"/target");
    }
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    seal(&mut header);
    let mut entry = header.to_vec();
    entry.extend_from_slice(content);
    entry.resize(entry.len() + (512 - content.len() % 512) % 512, 0);
    entry
}

fn seal(header: &mut [u8; 512]) {
    header[148..156].fill(b' ');
    let sum = header.iter().map(|byte| u32::from(*byte)).sum::<u32>();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
}

fn tar(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut archive = entries.concat();
    archive.resize(archive.len() + 1024, 0);
    archive
}

fn file(name: &str) -> Vec<u8> {
    raw_entry(name.as_bytes(), b'0', b"data")
}

/// Fetches `archive`, served under its own checksum, and returns the error.
fn rejected(archive: &[u8], limits: ExtractLimits) -> (FetchPackageError, bool) {
    let checksum = sha256_checksum(archive);
    let registry = MemoryRegistry::serving(archive);
    let cache = Directory::new("unsafe");
    let (package, version) = (package(), version());
    let fetcher = PackageFetcher::new(&cache.0, false).with_limits(limits);
    let error = fetcher
        .fetch(&request(&package, &version, &checksum), &registry.reader())
        .expect_err("the archive must be rejected");
    (
        error,
        cache.0.join("registry").join("..").join("registry").exists()
            && entry_of(&cache.0).exists(),
    )
}

/// REQ-PKG-0028
#[test]
fn a_safe_archive_of_the_same_helper_is_accepted() {
    let archive = tar(&[file("Actus.toml"), file("src/a.act")]);
    let registry = MemoryRegistry::serving(&archive);
    let cache = Directory::new("safe");
    let root = fetch(&cache.0, &registry, &sha256_checksum(&archive)).expect("a safe archive");
    assert!(root.join("src/a.act").is_file());
}

/// REQ-PKG-0028
#[test]
fn every_unsafe_entry_is_rejected_by_name_and_nothing_is_cached() {
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("absolute path", tar(&[file("/etc/passwd")]), "entry `/etc/passwd`: the path is absolute"),
        ("dot-dot", tar(&[file("../escape")]), "`..` component"),
        ("dot-dot inside", tar(&[file("src/../../escape")]), "`..` component"),
        ("dot", tar(&[file("./a")]), "`.` component"),
        ("empty component", tar(&[file("a//b")]), "empty component"),
        ("trailing slash", tar(&[file("a/")]), "empty component"),
        ("backslash", tar(&[file("a\\b")]), "backslash"),
        ("drive", tar(&[file("C:/x")]), "holds a `:`"),
        ("hard link", tar(&[raw_entry(b"link", b'1', b"")]), "entry `link`: a hard link"),
        ("symlink", tar(&[raw_entry(b"link", b'2', b"")]), "entry `link`: a symbolic link"),
        ("character device", tar(&[raw_entry(b"dev", b'3', b"")]), "a device"),
        ("block device", tar(&[raw_entry(b"dev", b'4', b"")]), "a device"),
        ("directory", tar(&[raw_entry(b"dir", b'5', b"")]), "a directory entry"),
        ("fifo", tar(&[raw_entry(b"pipe", b'6', b"")]), "a named pipe"),
        ("pax header", tar(&[raw_entry(b"pax", b'x', b"")]), "entry type `x`"),
        ("duplicate", tar(&[file("a"), file("a")]), "entry `a`: the path appears twice"),
        ("case duplicate", tar(&[file("a"), file("A")]), "appears twice"),
        ("file then directory", tar(&[file("a"), file("a/b")]), "already a parent path"),
        ("directory then file", tar(&[file("a/b"), file("a")]), "directory of another entry"),
        ("not utf-8", tar(&[raw_entry(&[b'a', 0xff, b'b'], b'0', b"")]), "not UTF-8"),
        ("empty name", tar(&[raw_entry(b"", b'0', b"")]), "the name is empty"),
    ];
    for (label, archive, expected) in cases {
        let (error, cached) = rejected(&archive, ExtractLimits::default());
        assert_eq!(error.kind(), FetchPackageErrorKind::UnsafeArchive, "{label}: {error}");
        assert!(error.to_string().contains(expected), "{label}: {error}");
        assert!(!cached, "{label}: nothing is cached");
    }
}

/// REQ-PKG-0028
#[test]
fn a_damaged_archive_is_rejected() {
    let good = tar(&[file("a")]);
    let mut bad_checksum = good.clone();
    bad_checksum[10] ^= 1;
    let mut not_ustar = raw_entry(b"a", b'0', b"data");
    not_ustar[257] = b'x';
    let mut seal_again = [0_u8; 512];
    seal_again.copy_from_slice(&not_ustar[..512]);
    seal(&mut seal_again);
    not_ustar[..512].copy_from_slice(&seal_again);
    let mut prefixed = raw_entry(b"a", b'0', b"data");
    prefixed[345] = b'p';
    let mut header = [0_u8; 512];
    header.copy_from_slice(&prefixed[..512]);
    seal(&mut header);
    prefixed[..512].copy_from_slice(&header);
    let mut trailing = good.clone();
    trailing.push(1);
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("header checksum", bad_checksum, "header checksum does not match"),
        ("not ustar", tar(&[not_ustar]), "not in ustar format"),
        ("name prefix", tar(&[prefixed]), "name prefix is not supported"),
        ("no end", good[..good.len() - 1024].to_vec(), "without its end-of-archive block"),
        ("cut inside content", good[..512 + 2].to_vec(), "ends inside its content"),
        ("data after the end", trailing, "data after its end-of-archive block"),
    ];
    for (label, archive, expected) in cases {
        let (error, cached) = rejected(&archive, ExtractLimits::default());
        assert_eq!(error.kind(), FetchPackageErrorKind::UnsafeArchive, "{label}: {error}");
        assert!(error.to_string().contains(expected), "{label}: {error}");
        assert!(!cached, "{label}");
    }
}

/// REQ-PKG-0028
#[test]
fn an_archive_over_the_limits_is_rejected() {
    let archive = tar(&[raw_entry(b"big", b'0', &[7; 600]), file("b")]);
    let bytes = ExtractLimits { maximum_total_bytes: 599, maximum_entries: 10 };
    let (error, cached) = rejected(&archive, bytes);
    assert!(
        error.to_string().contains("entry `big`: the archive is over its size limit"),
        "{error}"
    );
    assert!(!cached);
    let entries = ExtractLimits { maximum_total_bytes: 1 << 20, maximum_entries: 1 };
    let (error, _) = rejected(&archive, entries);
    assert!(error.to_string().contains("entry `b`: the archive is over its size limit"), "{error}");
    let registry = MemoryRegistry::serving(&archive);
    let cache = Directory::new("limits");
    assert!(
        fetch(&cache.0, &registry, &sha256_checksum(&archive)).is_ok(),
        "the default limits accept it"
    );
}
