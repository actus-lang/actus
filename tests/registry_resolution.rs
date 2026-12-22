//! ADR-0139 rules R2, R7 and R9: minimal version selection over registry
//! indexes. The indexes are in memory or in temporary directories read through
//! `file://`; no test touches the network.

#[path = "support/file_url.rs"]
mod file_url;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::{
    PackageName, RootRequirement, RuntimeProfile, Version, VersionConstraint, registry_requirements,
};
use actus::packages::registry::{
    IndexEntry, IndexError, IndexSource, PackageIdentity, ReaderIndexSource, ResolveError,
    ResolveErrorKind, ResolvedGraph, resolve,
};

const CHECKSUM: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
/// The default registry, so that messages name packages without a URL.
const REGISTRY: &str = "https://packages.actus-lang.org";

fn package(text: &str) -> PackageName {
    PackageName::parse(text).expect("a valid package name")
}

fn version(text: &str) -> Version {
    Version::parse(text).expect("a valid version")
}

fn identity(text: &str) -> PackageIdentity {
    PackageIdentity::new(REGISTRY, package(text))
}

/// One index line: `deps` are `(local name, package, requirement)`.
fn entry(name: &str, number: &str, deps: &[(&str, &str, &str)], yanked: bool) -> IndexEntry {
    let dependencies = deps
        .iter()
        .map(|(local, package_name, requirement)| actus::packages::registry::IndexDependency {
            local_name: (*local).to_owned(),
            package: package(package_name),
            requirement: VersionConstraint::parse(requirement).expect("a requirement"),
            registry: Some(REGISTRY.to_owned()),
        })
        .collect();
    IndexEntry {
        package: package(name),
        version: version(number),
        checksum: CHECKSUM.to_owned(),
        dependencies,
        compiler: version("0.3.0"),
        runtime: RuntimeProfile::Core,
        effects: Vec::new(),
        interface_hash: None,
        yanked,
    }
}

fn published(name: &str, number: &str) -> IndexEntry {
    entry(name, number, &[], false)
}

/// An index held in memory, by registry URL and package.
#[derive(Default)]
struct MemoryIndex {
    entries: BTreeMap<(String, String), Vec<IndexEntry>>,
    reversed: bool,
}

impl MemoryIndex {
    fn with(entries: Vec<IndexEntry>) -> Self {
        let mut index = Self::default();
        for entry in entries {
            index.add(REGISTRY, entry);
        }
        index
    }

    fn add(&mut self, registry: &str, entry: IndexEntry) {
        let key = (registry.to_owned(), entry.package.to_string());
        self.entries.entry(key).or_default().push(entry);
    }
}

impl IndexSource for MemoryIndex {
    fn versions(
        &self,
        registry_url: &str,
        package: &PackageName,
    ) -> Result<Vec<IndexEntry>, IndexError> {
        let key = (registry_url.to_owned(), package.to_string());
        let Some(found) = self.entries.get(&key) else {
            return Err(IndexError::not_served(&format!("{registry_url}/index/{package}")));
        };
        let mut found = found.clone();
        if self.reversed {
            found.reverse();
        }
        Ok(found)
    }
}

fn root(local_name: &str, package_name: &str, requirement: &str) -> RootRequirement {
    RootRequirement {
        via: Vec::new(),
        local_name: local_name.to_owned(),
        package: package(package_name),
        requirement: VersionConstraint::parse(requirement).expect("a requirement"),
        registry_url: REGISTRY.to_owned(),
    }
}

fn resolved(roots: &[RootRequirement], index: &MemoryIndex) -> ResolvedGraph {
    resolve(roots, index).unwrap_or_else(|error| panic!("{error}"))
}

/// The selected versions as `name version` strings, sorted.
fn selection(graph: &ResolvedGraph) -> Vec<String> {
    graph
        .packages
        .iter()
        .map(|package| format!("{} {}", package.identity.package(), package.entry.version))
        .collect()
}

fn failure(roots: &[RootRequirement], index: &MemoryIndex) -> ResolveError {
    resolve(roots, index).expect_err("the resolution must fail")
}

/// REQ-PKG-0020
#[test]
fn a_chain_selects_the_lowest_version_each_requirement_accepts() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[("b", "work/b", "^1.1")], false),
        published("work/a", "1.4.0"),
        published("work/b", "1.0.0"),
        published("work/b", "1.1.0"),
        published("work/b", "1.2.0"),
        published("work/b", "2.0.0"),
    ]);
    let graph = resolved(&[root("a", "work/a", "^1.0")], &index);
    assert_eq!(selection(&graph), ["work/a 1.0.0", "work/b 1.1.0"]);
    let a = graph.package(&identity("work/a")).expect("a is in the graph");
    assert_eq!(a.dependencies.len(), 1);
    assert_eq!(a.dependencies[0].local_name, "b");
    assert_eq!(a.dependencies[0].target, identity("work/b"));
    assert_eq!(graph.roots.len(), 1);
    assert_eq!(graph.roots[0].edge.local_name, "a");
}

/// REQ-PKG-0020
#[test]
fn a_newer_published_version_is_not_chosen() {
    let index = MemoryIndex::with(vec![published("work/a", "1.0.0"), published("work/a", "1.9.9")]);
    assert_eq!(selection(&resolved(&[root("a", "work/a", "^1")], &index)), ["work/a 1.0.0"]);
}

/// REQ-PKG-0020
#[test]
fn a_diamond_picks_the_highest_minimum_not_the_newest() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[("c", "work/c", "^1.2")], false),
        entry("work/b", "1.0.0", &[("c", "work/c", "^1.4")], false),
        published("work/c", "1.2.0"),
        published("work/c", "1.3.0"),
        published("work/c", "1.4.0"),
        published("work/c", "1.9.0"),
    ]);
    let graph = resolved(&[root("a", "work/a", "1"), root("b", "work/b", "1")], &index);
    assert_eq!(selection(&graph), ["work/a 1.0.0", "work/b 1.0.0", "work/c 1.4.0"]);
}

/// REQ-PKG-0020
#[test]
fn the_dependencies_of_the_selected_version_count_not_those_of_an_older_one() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[("c", "work/c", "^1.5")], false),
        published("work/a", "1.1.0"),
        entry("work/b", "1.0.0", &[("a", "work/a", "^1.1")], false),
        published("work/c", "1.0.0"),
        published("work/c", "1.5.0"),
    ]);
    let graph = resolved(&[root("a", "work/a", "^1"), root("b", "work/b", "^1")], &index);
    assert_eq!(selection(&graph), ["work/a 1.1.0", "work/b 1.0.0"], "a 1.1.0 needs no c");
}

/// REQ-PKG-0020
#[test]
fn a_selected_version_rises_when_a_dependent_asks_for_more() {
    let index = MemoryIndex::with(vec![
        published("work/a", "1.0.0"),
        entry("work/a", "1.2.0", &[("d", "work/d", "^1")], false),
        entry("work/b", "1.0.0", &[("a", "work/a", "^1.2")], false),
        published("work/d", "1.0.0"),
    ]);
    let graph = resolved(&[root("a", "work/a", "^1"), root("b", "work/b", "^1")], &index);
    assert_eq!(selection(&graph), ["work/a 1.2.0", "work/b 1.0.0", "work/d 1.0.0"]);
}

/// REQ-PKG-0020
#[test]
fn packages_that_depend_on_each_other_resolve() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[("b", "work/b", "^1")], false),
        entry("work/b", "1.0.0", &[("a", "work/a", "^1")], false),
    ]);
    let graph = resolved(&[root("a", "work/a", "^1")], &index);
    assert_eq!(selection(&graph), ["work/a 1.0.0", "work/b 1.0.0"]);
}

/// REQ-PKG-0020
#[test]
fn a_package_nothing_reaches_any_more_is_not_in_the_graph() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[("c", "work/c", "^1")], false),
        published("work/a", "1.1.0"),
        entry("work/b", "1.0.0", &[("a", "work/a", "^1.1")], false),
        published("work/c", "1.0.0"),
    ]);
    let graph = resolved(&[root("a", "work/a", "^1"), root("b", "work/b", "^1")], &index);
    assert_eq!(selection(&graph), ["work/a 1.1.0", "work/b 1.0.0"]);
}

/// REQ-PKG-0020
#[test]
fn packages_of_two_owners_with_one_name_are_two_packages() {
    let index =
        MemoryIndex::with(vec![published("alpha/wire", "1.0.0"), published("beta/wire", "2.3.0")]);
    let graph = resolved(
        &[root("wire_alpha", "alpha/wire", "^1"), root("wire_beta", "beta/wire", "^2")],
        &index,
    );
    assert_eq!(selection(&graph), ["alpha/wire 1.0.0", "beta/wire 2.3.0"]);
    let names = graph.roots.iter().map(|edge| edge.edge.local_name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["wire_alpha", "wire_beta"]);
}

/// REQ-PKG-0020
#[test]
fn one_package_on_two_registries_is_two_identities() {
    let mut index = MemoryIndex::default();
    index.add(REGISTRY, published("work/wire", "1.0.0"));
    index.add("https://other.test", published("work/wire", "1.2.0"));
    let mut other = root("wire_other", "work/wire", "^1");
    other.registry_url = "https://other.test/".to_owned();
    let graph = resolved(&[root("wire", "work/wire", "^1"), other], &index);
    assert_eq!(graph.packages.len(), 2);
    let versions = graph
        .packages
        .iter()
        .map(|package| {
            (package.identity.registry_url().to_owned(), package.entry.version.to_string())
        })
        .collect::<Vec<_>>();
    assert_eq!(
        versions,
        [
            ("https://other.test".to_owned(), "1.2.0".to_owned()),
            (REGISTRY.to_owned(), "1.0.0".to_owned())
        ]
    );
}

/// REQ-PKG-0021
#[test]
fn requirements_that_cannot_meet_name_both_paths() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[("pkg", "work/pkg", "^1.2")], false),
        entry("work/b", "1.0.0", &[("pkg", "work/pkg", "^2.0")], false),
        published("work/pkg", "1.2.0"),
        published("work/pkg", "2.0.0"),
    ]);
    let error = failure(&[root("a", "work/a", "1"), root("b", "work/b", "1")], &index);
    assert_eq!(error.kind(), ResolveErrorKind::Conflict);
    let message = error.to_string();
    assert!(message.contains("`work/pkg`"), "{message}");
    assert!(message.contains("root -> work/a 1.0.0 -> work/pkg ^1.2"), "{message}");
    assert!(message.contains("root -> work/b 1.0.0 -> work/pkg ^2.0"), "{message}");
    assert!(message.contains("selected version 2.0.0"), "{message}");
}

/// REQ-PKG-0021
#[test]
fn an_upper_bound_below_another_minimum_is_a_conflict() {
    let index =
        MemoryIndex::with(vec![published("work/pkg", "1.0.0"), published("work/pkg", "1.6.0")]);
    let error =
        failure(&[root("one", "work/pkg", "<1.5"), root("two", "work/pkg", ">=1.6")], &index);
    assert_eq!(error.kind(), ResolveErrorKind::Conflict);
    let message = error.to_string();
    assert!(message.contains("root -> work/pkg <1.5"), "{message}");
    assert!(message.contains("root -> work/pkg >=1.6"), "{message}");
}

/// REQ-PKG-0021
#[test]
fn a_requirement_no_version_satisfies_names_its_path_and_the_published_versions() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[("pkg", "work/pkg", "^3")], false),
        published("work/pkg", "1.0.0"),
        entry("work/pkg", "2.0.0", &[], true),
    ]);
    let error = failure(&[root("a", "work/a", "^1")], &index);
    assert_eq!(error.kind(), ResolveErrorKind::NoVersion);
    let message = error.to_string();
    assert!(message.contains("root -> work/a 1.0.0 -> work/pkg ^3"), "{message}");
    assert!(message.contains("1.0.0, 2.0.0 (yanked)"), "{message}");
}

/// REQ-PKG-0021
#[test]
fn a_package_the_registry_does_not_serve_names_its_path() {
    let index =
        MemoryIndex::with(vec![entry("work/a", "1.0.0", &[("pkg", "work/pkg", "^1")], false)]);
    let error = failure(&[root("a", "work/a", "^1")], &index);
    assert_eq!(error.kind(), ResolveErrorKind::Index);
    assert!(error.to_string().contains("needed by root -> work/a 1.0.0 -> work/pkg ^1"), "{error}");
}

/// REQ-PKG-0023
#[test]
fn a_yanked_minimum_moves_to_the_next_published_version() {
    let index = MemoryIndex::with(vec![
        entry("work/a", "1.0.0", &[], true),
        published("work/a", "1.1.0"),
        published("work/a", "1.2.0"),
    ]);
    assert_eq!(selection(&resolved(&[root("a", "work/a", "^1")], &index)), ["work/a 1.1.0"]);
}

/// REQ-PKG-0023
#[test]
fn a_yanked_version_is_never_selected_even_when_every_requirement_accepts_it() {
    let index = MemoryIndex::with(vec![
        published("work/a", "1.0.0"),
        entry("work/a", "1.2.0", &[], true),
        entry("work/b", "1.0.0", &[("a", "work/a", "=1.2.0")], false),
    ]);
    let error = failure(&[root("a", "work/a", "^1"), root("b", "work/b", "^1")], &index);
    assert_eq!(error.kind(), ResolveErrorKind::NoVersion);
    assert!(error.to_string().contains("1.2.0 (yanked)"), "{error}");
}

/// REQ-PKG-0023, REQ-PKG-0024
#[test]
fn the_selection_does_not_depend_on_any_earlier_lock() {
    let index = MemoryIndex::with(vec![
        published("work/a", "1.0.0"),
        published("work/a", "1.3.0"),
        entry("work/b", "1.0.0", &[("a", "work/a", "^1.3")], false),
    ]);
    let before = resolved(&[root("a", "work/a", "^1"), root("b", "work/b", "^1")], &index);
    assert_eq!(selection(&before), ["work/a 1.3.0", "work/b 1.0.0"], "a was raised by b");
    // The dependency on b is gone: the selection is the minimum again, not the
    // version a lockfile of the earlier graph would name.
    let after = resolved(&[root("a", "work/a", "^1")], &index);
    assert_eq!(selection(&after), ["work/a 1.0.0"]);
}

/// REQ-PKG-0020, REQ-PKG-0005
#[test]
fn a_pre_release_is_selected_only_when_a_requirement_names_one() {
    let index = MemoryIndex::with(vec![
        published("work/a", "1.0.0"),
        published("work/a", "1.1.0-beta.1"),
        published("work/b", "2.0.0-rc.1"),
        published("work/b", "2.0.0"),
    ]);
    let plain = resolved(&[root("a", "work/a", ">=1.0.0")], &index);
    assert_eq!(selection(&plain), ["work/a 1.0.0"]);
    let named = resolved(&[root("a", "work/a", "^1.1.0-beta.1")], &index);
    assert_eq!(selection(&named), ["work/a 1.1.0-beta.1"]);
    let release = resolved(&[root("b", "work/b", "^2")], &index);
    assert_eq!(selection(&release), ["work/b 2.0.0"]);
    let candidate = resolved(&[root("b", "work/b", "^2.0.0-rc.1")], &index);
    assert_eq!(selection(&candidate), ["work/b 2.0.0-rc.1"]);
}

/// REQ-PKG-0022, REQ-PKG-0024
#[test]
fn the_graph_does_not_depend_on_the_order_of_requirements_or_of_the_index() {
    let entries = vec![
        entry("work/a", "1.0.0", &[("c", "work/c", "^1.2"), ("b", "work/b", "^1")], false),
        entry("work/b", "1.0.0", &[("c", "work/c", "^1.4")], false),
        published("work/b", "1.1.0"),
        published("work/c", "1.2.0"),
        published("work/c", "1.4.0"),
        published("work/c", "1.8.0"),
    ];
    let forward = MemoryIndex::with(entries.clone());
    let mut backward = MemoryIndex::with(entries);
    backward.reversed = true;
    let roots = [root("a", "work/a", "^1"), root("z", "work/c", "^1.3"), root("b", "work/b", "^1")];
    let mut shuffled = roots.to_vec();
    shuffled.reverse();
    let first = resolved(&roots, &forward);
    assert_eq!(first, resolved(&roots, &forward), "twice gives the same graph");
    assert_eq!(first, resolved(&roots, &backward), "index order does not matter");
    assert_eq!(first, resolved(&shuffled, &forward), "requirement order does not matter");
    let names = selection(&first);
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

/// REQ-PKG-0024
#[test]
fn the_dependencies_of_one_index_line_are_read_by_local_name() {
    let index = MemoryIndex::with(vec![
        entry(
            "work/a",
            "1.0.0",
            &[("two", "work/pkg", "^4.0"), ("one", "work/pkg", "^3.0")],
            false,
        ),
        published("work/pkg", "1.0.0"),
    ]);
    let message = failure(&[root("a", "work/a", "^1")], &index).to_string();
    assert!(message.contains("satisfies `^3.0`"), "{message}");
}

/// A registry in a temporary directory, removed when the test ends.
struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "actus-registry-resolution-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("create directory");
        Self(path)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn index_line(name: &str, number: &str, dependencies: &str) -> String {
    format!(
        "{{\"name\":\"{name}\",\"version\":\"{number}\",\"sha256\":\"{CHECKSUM}\",\"compiler\":\"0.3.0\",\"runtime\":\"core\",\"dependencies\":[{dependencies}]}}\n"
    )
}

/// REQ-PKG-0022
#[test]
fn a_file_registry_resolves_through_the_reader_source() {
    let directory = Directory::new();
    let url = file_url::file_url(&directory.0);
    let wire_dependency = format!(
        "{{\"name\":\"codec\",\"package\":\"work/codec\",\"requirement\":\"^1.1\",\"registry\":\"{url}\"}}"
    );
    directory.write(
        "index/work/wire",
        &format!(
            "{}{}",
            index_line("work/wire", "1.0.0", &wire_dependency),
            index_line("work/wire", "1.2.0", "")
        ),
    );
    directory.write(
        "index/work/codec",
        &format!(
            "{}{}",
            index_line("work/codec", "1.1.0", ""),
            index_line("work/codec", "1.3.0", "")
        ),
    );
    let mut wire = root("wire", "work/wire", "^1");
    wire.registry_url = url.clone();
    let graph = resolve(&[wire], &ReaderIndexSource).expect("resolves");
    assert_eq!(selection(&graph), ["work/codec 1.1.0", "work/wire 1.0.0"]);
    let mut missing = root("gone", "work/gone", "^1");
    missing.registry_url = url;
    let error = resolve(&[missing], &ReaderIndexSource).expect_err("the package is not served");
    assert_eq!(error.kind(), ResolveErrorKind::Index);
    assert!(error.to_string().contains("index/work/gone"), "{error}");
}

fn write_manifest(directory: &Directory, relative: &str, dependencies: &str) -> PathBuf {
    directory.write(
        relative,
        &format!(
            "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n\n[dependencies]\n{dependencies}"
        ),
    );
    directory.0.join(relative)
}

/// REQ-PKG-0019
#[test]
fn the_requirements_of_path_packages_join_the_graph() {
    let directory = Directory::new();
    write_manifest(
        &directory,
        "board/Actus.toml",
        "pkg = { package = \"work/pkg\", version = \"^2.0\" }\n",
    );
    let manifest = write_manifest(
        &directory,
        "app/Actus.toml",
        "board = { path = \"../board\" }\na = { package = \"work/a\", version = \"^1\" }\n",
    );
    let roots = registry_requirements(&manifest).expect("the manifests are valid");
    let described = roots
        .iter()
        .map(|requirement| {
            format!(
                "{}|{}|{}",
                requirement.via.join("/"),
                requirement.local_name,
                requirement.package
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(described, ["|a|work/a", "board|pkg|work/pkg"]);
    assert!(
        roots
            .iter()
            .all(|requirement| requirement.registry_url == "https://packages.actus-lang.org")
    );
    let index = {
        let mut index = MemoryIndex::default();
        for entry in [
            entry("work/a", "1.0.0", &[("pkg", "work/pkg", "^1.2")], false),
            published("work/pkg", "1.2.0"),
            published("work/pkg", "2.0.0"),
        ] {
            index.add("https://packages.actus-lang.org", entry);
        }
        index
    };
    // Both requirements on work/pkg are on the default registry, so they meet
    // in one package.
    let error = resolve(&roots, &index).expect_err("^2.0 of the board and ^1.2 of a cannot meet");
    let message = error.to_string();
    assert!(message.contains("root -> board -> work/pkg ^2.0"), "{message}");
    assert!(message.contains("work/a 1.0.0 -> work/pkg ^1.2"), "{message}");
}

/// REQ-PKG-0019
#[test]
fn a_cycle_of_path_packages_is_rejected() {
    let directory = Directory::new();
    write_manifest(&directory, "one/Actus.toml", "two = { path = \"../two\" }\n");
    write_manifest(&directory, "two/Actus.toml", "one = { path = \"../one\" }\n");
    let error = registry_requirements(&directory.0.join("one/Actus.toml")).expect_err("a cycle");
    assert!(error.to_string().contains("DependencyCycle"), "{error}");
}
