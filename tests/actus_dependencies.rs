use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::{ActusLock, CompilerConfiguration};
use actus::lexer::scan;
use actus::modules::{ModuleResolver, resolve_imports};
use actus::parser::parse;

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
        let root = std::env::temp_dir().join(format!("actus-dependencies-{stamp}"));
        fs::create_dir_all(&root).expect("create fixture root");
        Self { root }
    }

    fn write(&self, relative: &str, source: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create parent");
        fs::write(path, source).expect("write fixture");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn dependency_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write(
        "app/Actus.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { path = \"../foo\" }\n",
    );
    fixture.write(
        "app/src/main.act",
        "import foo; verb main() -> Int { return foo::add(left: 40, right: 2); }\n",
    );
    fixture.write(
        "foo/Actus.toml",
        "[package]\nname = \"foo\"\nversion = \"1.2.0\"\nkind = \"library\"\n",
    );
    fixture.write("foo/src/lib.act", "open foo;");
    fixture.write("foo/src/foo/foo.act", "open ops;");
    fixture.write(
        "foo/src/foo/ops.act",
        "open verb add(erg left: Int, erg right: Int) -> Int { return left + right; }",
    );
    let _ = actus::configuration::ActusLock::sync(&fixture.root.join("app/Actus.toml"));
    fixture
}

#[test]
fn resolves_a_local_package_namespace_from_actus_manifest() {
    let fixture = dependency_fixture();
    let manifest = fixture.root.join("app/Actus.toml");
    let configuration = CompilerConfiguration::from_manifest(&manifest).expect("load manifest");
    let source = fs::read_to_string(fixture.root.join("app/src/main.act")).expect("read source");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty());
    let program = parse(tokens).expect("parse source");
    let expanded = resolve_imports(
        &program,
        &ModuleResolver::with_dependencies(
            configuration.source_root(),
            configuration.dependency_roots(),
        ),
    )
    .expect("resolve local package import");
    assert!(expanded.declarations.iter().any(|declaration| {
        matches!(
            declaration,
            actus::ast::TopLevelDecl::ExternalVerb(verb) if verb.name == "foo::add"
        )
    }));
}

#[test]
fn records_local_dependency_path_and_content_checksum_in_lockfile() {
    let fixture = dependency_fixture();
    let manifest = fixture.root.join("app/Actus.toml");
    let lock = ActusLock::generate_from_manifest(&manifest).expect("generate lockfile");
    let package =
        lock.packages.iter().find(|package| package.name == "foo").expect("foo lock entry");
    assert_eq!(package.source.as_deref(), Some("path"));
    assert_eq!(package.path.as_deref(), Some("../foo"));
    assert!(package.checksum.as_deref().is_some_and(|checksum| checksum.len() == 71));
}

#[test]
fn ignores_generated_lockfiles_when_hashing_local_dependencies() {
    let fixture = dependency_fixture();
    let manifest = fixture.root.join("app/Actus.toml");
    let before = ActusLock::generate_from_manifest(&manifest).expect("generate initial lockfile");
    fixture.write("foo/Actus.lock", "lockfile_version = 1\n");
    let after = ActusLock::generate_from_manifest(&manifest).expect("generate updated lockfile");
    let before_checksum = before
        .packages
        .iter()
        .find(|package| package.name == "foo")
        .and_then(|package| package.checksum.as_deref());
    let after_checksum = after
        .packages
        .iter()
        .find(|package| package.name == "foo")
        .and_then(|package| package.checksum.as_deref());
    assert_eq!(before_checksum, after_checksum);
}

#[test]
fn rejects_a_missing_local_dependency_manifest() {
    let fixture = Fixture::new();
    fixture.write(
        "app/Actus.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nmissing = { path = \"../missing\" }\n",
    );
    let error = CompilerConfiguration::from_manifest(&fixture.root.join("app/Actus.toml"))
        .expect_err("missing dependency must fail");
    assert!(error.to_string().contains("InvalidDependencyPath"));
}

#[test]
fn enforces_a_local_dependency_version_constraint() {
    let fixture = dependency_fixture();
    fixture.write(
        "app/Actus.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { path = \"../foo\", version = \"^1.0.0\" }\n",
    );
    CompilerConfiguration::from_manifest(&fixture.root.join("app/Actus.toml"))
        .expect("compatible local dependency should resolve");
    fixture.write(
        "app/Actus.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { path = \"../foo\", version = \"^2.0.0\" }\n",
    );
    let error = CompilerConfiguration::from_manifest(&fixture.root.join("app/Actus.toml"))
        .expect_err("incompatible local dependency must fail");
    assert!(error.to_string().contains("VersionConflict"));
}

/// REQ-PKG-0009
#[test]
fn rejects_a_bare_version_string_dependency() {
    let fixture = dependency_fixture();
    fixture.write(
        "app/Actus.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = \"2.0.0\"\n",
    );
    let error = CompilerConfiguration::from_manifest(&fixture.root.join("app/Actus.toml"))
        .expect_err("a bare version string must fail");
    let message = error.to_string();
    assert!(message.contains("bare version string"), "{message}");
    assert!(message.contains("package = \"<owner>/<name>\""), "{message}");
}

/// REQ-PKG-0009
#[test]
fn rejects_the_package_dependencies_key() {
    let fixture = dependency_fixture();
    fixture.write(
        "app/Actus.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[package.dependencies]\nfoo = \"1.0.0\"\n",
    );
    let error = CompilerConfiguration::from_manifest(&fixture.root.join("app/Actus.toml"))
        .expect_err("the removed key must fail");
    assert!(error.to_string().contains("`[package] dependencies` is not a manifest key"));
}
