//! The registry packages of a build (ADR-0139 rules R10 and R9).
//!
//! A build never resolves: it reads the `[[registry_package]]` entries of
//! `Actus.lock`, fetches each archive that is not in the cache through
//! [`PackageFetcher`], and gives the source root of each package to the
//! dependency graph exactly as the source root of a path dependency. The
//! dependencies of a registry package are the edges of its lock entry.
//!
//! The import names of a build are one namespace (`dependency_roots`), so one
//! local name may name only one package in the whole graph.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use super::graph::{DependencyGraph, DependencyPackage};
use super::requirements::registry_requirements_with_effects;
use crate::configuration::ConfigurationError;
use crate::configuration::lockfile::ActusLock;
use crate::configuration::lockfile::{LoadPolicy, MissingLockfile};
use crate::configuration::lockfile::{LockedRegistryPackage, normalize};
use crate::configuration::manifest;
use crate::packages::identity::PackageName;
use crate::packages::identity::Version;
use crate::packages::interface::package_effect_set;
use crate::packages::registry::{
    AllowedEffects, ArchiveRequest, PackageFetcher, RegistryContext, RegistryReader,
    RootRequirement,
};

type Identity = (String, String);

/// Where the archives of a build come from: the cache the downloads go to and,
/// when the manifest names a vendor directory, the archives that `actus
/// vendor` copied there.
///
/// REQ-PKG-0044
struct PackageSource {
    fetcher: PackageFetcher,
    vendor: Option<PathBuf>,
}

/// The vendored archive of `package` at `version` in `vendor`:
/// `<owner>/<name>/<version>.tar`.
pub(super) fn vendored_archive(vendor: &Path, package: &str, version: &Version) -> PathBuf {
    vendor.join(package).join(format!("{version}.tar"))
}

/// A local name and the package it names.
struct Claim {
    root: PathBuf,
    /// What names the package in a message: `work/wire 1.0.0`, or the path.
    label: String,
    /// How the build reaches the local name: `root -> work/a 1.0.0 -> wire`.
    path: String,
}

/// A fetched registry package.
struct Fetched {
    source_root: PathBuf,
    label: String,
    /// The effects the package performs, from its sources, sorted.
    effects: Vec<String>,
    /// The path from the root to this package, up to the local name that
    /// reaches it.
    reached_by: Vec<String>,
}

/// Adds the registry packages of the lockfile next to the manifest at
/// `manifest_path` to `graph`, in place of the unresolved entries that stand
/// for them. A lockfile that is missing, out of date or has no registry
/// entries adds nothing: loading reports those.
///
/// A command that builds (`MissingLockfile::Require`) downloads the archives
/// the cache lacks. A command that only reads the project, such as the
/// language server, never downloads: it uses the cached packages and, when one
/// is missing, adds none.
///
/// REQ-PKG-0035, REQ-PKG-0036
pub(in crate::configuration) fn attach(
    manifest_path: &Path,
    graph: &mut DependencyGraph,
    policy: &LoadPolicy,
) -> Result<(), ConfigurationError> {
    let downloads = policy.missing_lockfile() == MissingLockfile::Require;
    let context = policy.registry();
    match attach_packages(manifest_path, graph, context, !downloads || context.offline()) {
        Err(_) if !downloads => Ok(()),
        result => result,
    }
}

fn attach_packages(
    manifest_path: &Path,
    graph: &mut DependencyGraph,
    context: &RegistryContext,
    offline: bool,
) -> Result<(), ConfigurationError> {
    let (requirements, allowed) = registry_requirements_with_effects(manifest_path)?;
    if requirements.is_empty() {
        return Ok(());
    }
    let Ok(source) = fs::read_to_string(manifest_path.with_file_name("Actus.lock")) else {
        return Ok(());
    };
    let Ok(lock) = ActusLock::parse(&source) else { return Ok(()) };
    if lock.registry_packages.is_empty() || lock.validate_against_manifest(manifest_path).is_err() {
        return Ok(());
    }
    let parsed = manifest::read(manifest_path)?;
    let manifest_directory = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let fetcher = PackageSource {
        fetcher: PackageFetcher::new(cache_root(context)?, offline),
        vendor: parsed.vendor.map(|vendor| manifest_directory.join(vendor.directory)),
    };
    attach_locked(graph, &lock, &fetcher, (&requirements, &allowed))
}

/// Adds the registry packages of `lock`, a lockfile that `actus lock` would
/// write for the manifest at `manifest_path` and that is not on disk, to
/// `graph`. This is how the earlier version of a package is loaded at
/// publication: its archive holds no lockfile (REQ-PKG-0067), so its
/// dependencies were resolved just now, and they are fetched through the cache
/// as for any build, downloaded unless the context is offline. A vendor
/// directory of the archived manifest is not read: a consumer of a package
/// never reads it either.
///
/// REQ-PKG-0084
pub(in crate::configuration) fn attach_resolved(
    manifest_path: &Path,
    graph: &mut DependencyGraph,
    lock: &ActusLock,
    context: &RegistryContext,
) -> Result<(), ConfigurationError> {
    let (requirements, allowed) = registry_requirements_with_effects(manifest_path)?;
    if requirements.is_empty() {
        return Ok(());
    }
    let fetcher = PackageSource {
        fetcher: PackageFetcher::new(cache_root(context)?, context.offline()),
        vendor: None,
    };
    attach_locked(graph, lock, &fetcher, (&requirements, &allowed))
}

fn cache_root(context: &RegistryContext) -> Result<PathBuf, ConfigurationError> {
    context.cache_root().map(Path::to_path_buf).ok_or_else(|| {
        ConfigurationError::new(
            "cannot find the package cache: set ACTUS_HOME or HOME to say where registry packages are cached",
        )
    })
}

/// Fetches every package of `lock` that the requirements reach, checks their
/// effects and adds them to `graph`.
fn attach_locked(
    graph: &mut DependencyGraph,
    lock: &ActusLock,
    fetcher: &PackageSource,
    (requirements, allowed): (&[RootRequirement], &AllowedEffects),
) -> Result<(), ConfigurationError> {
    let mut claims = path_claims(graph);
    let mut fetched: BTreeMap<Identity, Fetched> = BTreeMap::new();
    let mut queue: VecDeque<Identity> = VecDeque::new();
    for requirement in requirements {
        let identity = (normalize(&requirement.registry_url), requirement.package.to_string());
        let mut prefix = vec!["root".to_owned()];
        prefix.extend(requirement.via.iter().cloned());
        let local = &requirement.local_name;
        reach(lock, fetcher, &identity, local, &prefix, &mut fetched, &mut claims)?;
        queue.push_back(identity);
    }
    follow_edges(lock, fetcher, queue, &mut fetched, &mut claims)?;
    check_allowed_effects(requirements, allowed, &fetched)?;
    add_to_graph(graph, lock, &fetched, &claims)
}

/// The local names that path dependencies already claim.
fn path_claims(graph: &DependencyGraph) -> BTreeMap<String, Claim> {
    graph
        .roots
        .iter()
        .map(|(name, root)| {
            let claim = Claim {
                root: root.clone(),
                label: format!("the local package at `{}`", root.display()),
                path: "a path dependency".to_owned(),
            };
            (name.clone(), claim)
        })
        .collect()
}

/// Fetches every package the edges of the lock entries reach, breadth first.
fn follow_edges(
    lock: &ActusLock,
    fetcher: &PackageSource,
    mut queue: VecDeque<Identity>,
    fetched: &mut BTreeMap<Identity, Fetched>,
    claims: &mut BTreeMap<String, Claim>,
) -> Result<(), ConfigurationError> {
    let mut visited = std::collections::BTreeSet::new();
    while let Some(identity) = queue.pop_front() {
        if !visited.insert(identity.clone()) {
            continue;
        }
        let entry = entry_of(lock, &identity)?;
        let mut prefix = fetched[&identity].reached_by.clone();
        prefix.push(fetched[&identity].label.clone());
        for edge in &entry.dependencies {
            let target = edge.target_identity();
            reach(lock, fetcher, &target, &edge.name, &prefix, fetched, claims)?;
            queue.push_back(target);
        }
    }
    Ok(())
}

/// Fetches the package at `identity` once, and claims `local_name` for it.
fn reach(
    lock: &ActusLock,
    fetcher: &PackageSource,
    identity: &Identity,
    local_name: &str,
    prefix: &[String],
    fetched: &mut BTreeMap<Identity, Fetched>,
    claims: &mut BTreeMap<String, Claim>,
) -> Result<(), ConfigurationError> {
    if !fetched.contains_key(identity) {
        let entry = entry_of(lock, identity)?;
        let source_root = fetch_source_root(fetcher, entry)?;
        let label = format!("{} {}", entry.package, entry.version);
        let effects = checked_effects(&source_root, &label, &entry.effects)?;
        fetched.insert(
            identity.clone(),
            Fetched { source_root, label, effects, reached_by: prefix.to_vec() },
        );
    }
    let package = &fetched[identity];
    let path = format!("{} -> {local_name}", prefix.join(" -> "));
    claim(claims, local_name, &package.source_root, &package.label, path)
}

/// The effects the package performs, read from the exported declarations of
/// its sources. They must be the ones the index line claimed, which the
/// lockfile records: an index that claims fewer effects than the package
/// performs is wrong, and a build does not trust it. The effects are read
/// without a compilation plan, so loading a project resolves no type: an
/// effect is declared by name.
///
/// REQ-EFF-0003
fn checked_effects(
    source_root: &Path,
    label: &str,
    claimed: &[String],
) -> Result<Vec<String>, ConfigurationError> {
    let effects = package_effect_set(source_root).map_err(|error| {
        ConfigurationError::new(format!("cannot read the interface of {label}: {error}"))
    })?;
    let performed = effects.iter().map(|effect| effect.name().to_owned()).collect::<Vec<_>>();
    let mut claimed = claimed.to_vec();
    claimed.sort();
    if performed != claimed {
        return Err(ConfigurationError::new(format!(
            "the registry says {label} performs [{}], but the package performs [{}]",
            claimed.join(", "),
            performed.join(", ")
        )));
    }
    Ok(performed)
}

/// A dependency with an `effects` list may perform only the effects of the
/// list, whatever its index line says.
///
/// REQ-EFF-0003
fn check_allowed_effects(
    requirements: &[RootRequirement],
    allowed: &AllowedEffects,
    fetched: &BTreeMap<Identity, Fetched>,
) -> Result<(), ConfigurationError> {
    for requirement in requirements {
        let Some(list) = allowed.list(&requirement.via, &requirement.local_name) else { continue };
        let identity = (normalize(&requirement.registry_url), requirement.package.to_string());
        let package = &fetched[&identity];
        let refused = package
            .effects
            .iter()
            .filter(|performed| !list.iter().any(|effect| effect.name() == performed.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        if !refused.is_empty() {
            return Err(ConfigurationError::new(format!(
                "{} performs effects that dependency `{}` does not allow: {}",
                package.label,
                requirement.local_name,
                refused.join(", ")
            )));
        }
    }
    Ok(())
}

/// REQ-PKG-0038
fn claim(
    claims: &mut BTreeMap<String, Claim>,
    local_name: &str,
    root: &Path,
    label: &str,
    path: String,
) -> Result<(), ConfigurationError> {
    match claims.get(local_name) {
        Some(existing) if existing.root == root => Ok(()),
        Some(existing) => Err(ConfigurationError::new(format!(
            "the local name `{local_name}` names two packages: {} ({}) and {label} ({path}); one local name means one package in a build",
            existing.label, existing.path
        ))),
        None => {
            let claim = Claim { root: root.to_owned(), label: label.to_owned(), path };
            claims.insert(local_name.to_owned(), claim);
            Ok(())
        }
    }
}

fn entry_of<'a>(
    lock: &'a ActusLock,
    identity: &Identity,
) -> Result<&'a LockedRegistryPackage, ConfigurationError> {
    lock.registry_packages.iter().find(|entry| &entry_identity(entry) == identity).ok_or_else(
        || {
            ConfigurationError::new(format!(
                "Actus.lock does not lock `{}` of the registry {}; run `actus lock` to update it",
                identity.1, identity.0
            ))
        },
    )
}

fn entry_identity(entry: &LockedRegistryPackage) -> Identity {
    (normalize(entry.registry_url()), entry.package.clone())
}

/// Fetches the archive of `entry` into the cache and returns the source root
/// of the package it holds.
fn fetch_source_root(
    fetcher: &PackageSource,
    entry: &LockedRegistryPackage,
) -> Result<PathBuf, ConfigurationError> {
    let label = format!("{} {}", entry.package, entry.version);
    let package = PackageName::parse(&entry.package).map_err(ConfigurationError::new)?;
    let version = Version::parse(&entry.version)
        .map_err(|error| ConfigurationError::new(format!("{label}: {error}")))?;
    let request = ArchiveRequest {
        registry_url: entry.registry_url(),
        package: &package,
        version: &version,
        checksum: &entry.checksum,
    };
    let reader = RegistryReader::open(entry.registry_url())
        .map_err(|error| ConfigurationError::new(format!("{label}: {error}")))?;
    let fetched = match &fetcher.vendor {
        Some(vendor) => fetcher
            .fetcher
            .fetch_vendored(&request, &vendored_archive(vendor, &entry.package, &version)),
        None => fetcher.fetcher.fetch(&request, &reader),
    };
    let directory = fetched.map_err(|error| ConfigurationError::new(error.to_string()))?;
    package_source_root(&directory, &label)
}

/// The canonical source root of the extracted package in `directory`, which
/// holds its `Actus.toml`. `label` names the package in the messages.
fn package_source_root(directory: &Path, label: &str) -> Result<PathBuf, ConfigurationError> {
    let Some(manifest_path) = manifest::manifest_in_directory(directory) else {
        return Err(ConfigurationError::new(format!("the archive of {label} holds no Actus.toml")));
    };
    let parsed = manifest::read(&manifest_path)?;
    let source_root = manifest::source_root(&parsed, directory);
    fs::canonicalize(&source_root).map_err(|_| {
        ConfigurationError::new(format!(
            "InvalidSourceRoot: the package {label} has no source root `{}`",
            source_root.display()
        ))
    })
}

/// Adds the fetched registry packages to the graph; a package is identified by
/// the local name that names it, and the local name names the package as a
/// whole (REQ-PKG-0008).
fn add_to_graph(
    graph: &mut DependencyGraph,
    lock: &ActusLock,
    fetched: &BTreeMap<Identity, Fetched>,
    claims: &BTreeMap<String, Claim>,
) -> Result<(), ConfigurationError> {
    graph.packages.retain(|package| package.source_root.is_some() || package.path.is_some());
    for entry in &lock.registry_packages {
        let Some(package) = fetched.get(&entry_identity(entry)) else { continue };
        let manifest_directory = package.source_root.parent().unwrap_or(&package.source_root);
        // The identity of a registry package in a build is the local name that
        // names it, so two owners' packages of one `<name>` do not collide.
        let name = claims
            .iter()
            .find(|(_, claim)| claim.root == package.source_root)
            .inspect(|(local, _)| {
                graph.canonical_packages.insert((*local).clone(), entry.package.clone());
            })
            .map(|(local, _)| local.clone())
            .or_else(|| {
                manifest::manifest_in_directory(manifest_directory)
                    .and_then(|path| manifest::read(&path).ok())
                    .map(|parsed| parsed.package.name)
            })
            .unwrap_or_else(|| entry.package.clone());
        graph.packages.push(DependencyPackage {
            identity_name: name,
            source_root: Some(package.source_root.clone()),
            name: entry.package.clone(),
            version: entry.version.clone(),
            path: None,
            checksum: Some(entry.checksum.clone()),
        });
    }
    for (name, claim) in claims {
        if !graph.roots.contains_key(name) {
            graph.roots.insert(name.clone(), claim.root.clone());
        }
    }
    graph.packages.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(())
}
