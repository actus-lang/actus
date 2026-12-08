//! Unit tests of the configuration module: when a project needs a lockfile and
//! how the dependencies of a manifest are read.

use super::dependency_source::{DependencySource, RegistryDependency, dependency_sources};
use super::manifest::ActusManifest;
use super::registries::DEFAULT_REGISTRY_URL;
use super::{ActusLock, LockedPackage, RuntimeProfile, SourceLimitMode};

fn lock(runtime: RuntimeProfile, source_limits: SourceLimitMode) -> ActusLock {
    let mut lock = ActusLock::from_packages(Vec::new());
    lock.runtime = runtime;
    lock.source_limits = source_limits;
    lock
}

#[test]
fn a_core_lock_with_nothing_to_record_is_not_needed() {
    assert!(!lock(RuntimeProfile::Core, SourceLimitMode::Enabled).is_needed());
}

#[test]
fn a_freestanding_lock_with_nothing_to_record_is_not_needed() {
    assert!(!lock(RuntimeProfile::Freestanding, SourceLimitMode::Enabled).is_needed());
}

#[test]
fn the_std_runtime_needs_a_lock() {
    assert!(lock(RuntimeProfile::Std, SourceLimitMode::Enabled).is_needed());
}

#[test]
fn limitless_source_limits_need_a_lock() {
    assert!(lock(RuntimeProfile::Core, SourceLimitMode::Limitless).is_needed());
}

#[test]
fn a_dependency_needs_a_lock() {
    let package = LockedPackage {
        name: "helper".to_owned(),
        version: "0.1.0".to_owned(),
        source: Some("path".to_owned()),
        path: Some("../helper".to_owned()),
        checksum: None,
    };
    assert!(ActusLock::from_packages(vec![package]).is_needed());
}

/// The registry dependency `name` of a manifest made of `dependencies`.
fn registry_dependency(dependencies: &str, name: &str) -> RegistryDependency {
    let manifest = format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[registries]\nwork = \"file:///srv/work\"\n\n[dependencies]\n{dependencies}"
    );
    let manifest: ActusManifest = toml::from_str(&manifest).expect("manifest should parse");
    match dependency_sources(&manifest).expect("dependencies should be accepted").remove(name) {
        Some(DependencySource::Registry(dependency)) => dependency,
        other => panic!("`{name}` must be a registry dependency, found {other:?}"),
    }
}

/// REQ-PKG-0009, REQ-PKG-0010
#[test]
fn a_registry_dependency_without_registry_comes_from_the_default_registry() {
    let dependency =
        registry_dependency("wire = { package = \"work/wire\", version = \"^1.0\" }\n", "wire");
    assert_eq!(dependency.package.to_string(), "work/wire");
    assert_eq!(dependency.requirement.to_string(), "^1.0");
    assert_eq!(dependency.requirement_text, "^1.0");
    assert_eq!(dependency.registry, None);
    assert_eq!(dependency.registry_url, DEFAULT_REGISTRY_URL);
    assert!(dependency.effects.is_empty());
}

/// REQ-PKG-0010, REQ-PKG-0011
#[test]
fn a_registry_dependency_keeps_its_registry_and_effects() {
    let dependency = registry_dependency(
        "serial = { package = \"work/serial\", version = \"=1.2.3\", registry = \"work\", effects = [\"network\", \"clock\"] }\n",
        "serial",
    );
    assert_eq!(dependency.registry.as_deref(), Some("work"));
    assert_eq!(dependency.registry_url, "file:///srv/work");
    let names = dependency.effects.iter().map(|effect| effect.name()).collect::<Vec<_>>();
    assert_eq!(names, ["network", "clock"]);
}

/// REQ-PKG-0010
#[test]
fn the_default_registry_is_the_actus_package_host() {
    assert_eq!(DEFAULT_REGISTRY_URL, "https://packages.actus-lang.org");
}

/// REQ-PKG-0033
#[test]
fn a_lock_that_holds_only_registry_packages_is_needed() {
    let entry = super::LockedRegistryPackage {
        package: "work/wire".to_owned(),
        version: "1.0.0".to_owned(),
        source: "registry+https://packages.example.com".to_owned(),
        checksum: format!("sha256:{}", "0".repeat(64)),
        dependencies: Vec::new(),
        effects: Vec::new(),
    };
    let lock = ActusLock::from_packages(Vec::new()).with_registry_packages(vec![entry]);
    assert!(lock.is_needed());
    assert!(!ActusLock::from_packages(Vec::new()).is_needed());
}

/// A relative path is written with `/` in a diagnostic, whatever separator the
/// platform builds it with.
#[test]
fn a_package_relative_path_is_written_with_forward_slashes() {
    let relative: std::path::PathBuf = ["src", "ops", "lib.act"].iter().collect();
    assert_eq!(super::path_dependency_checks::slash_separated(&relative), "src/ops/lib.act");
}

fn description_error(description: &str) -> Option<String> {
    let manifest = format!(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\ndescription = {}\n",
        toml::Value::String(description.to_owned())
    );
    let manifest: ActusManifest = toml::from_str(&manifest).expect("manifest should parse");
    super::manifest::validate(&manifest, false).err().map(|error| format!("{error:?}"))
}

/// REQ-PKG-0082
#[test]
fn a_description_of_one_to_two_hundred_characters_on_one_line_is_accepted() {
    for description in ["x", "Returns a greeting text; a test package.", &"ä".repeat(200)] {
        assert_eq!(description_error(description), None, "{description}");
    }
}

/// REQ-PKG-0082
#[test]
fn an_empty_too_long_or_multi_line_description_is_refused_at_the_value() {
    let long = "x".repeat(201);
    for description in ["", long.as_str(), "two\nlines", "tab\there", "bell\u{7}", "nul\u{0}"] {
        let message = description_error(description).expect("refused");
        assert!(message.contains("package.description"), "{description:?}: {message}");
    }
}
