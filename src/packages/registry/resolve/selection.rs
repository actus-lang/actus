use std::collections::BTreeMap;

use super::allowed_effects::AllowedEffects;
use super::error::{ResolveError, ResolveErrorKind};
use super::explain::Context;
use super::gather::{Gathered, Request, sorted_roots};
use super::graph::{
    PackageIdentity, ResolvedEdge, ResolvedGraph, ResolvedPackage, RootEdge, dependency_identity,
};
use super::root_requirement::RootRequirement;
use super::source::IndexSource;
use crate::packages::registry::IndexEntry;

/// The versions of every package read so far, each list ascending by version.
struct IndexCache<'a> {
    source: &'a dyn IndexSource,
    loaded: BTreeMap<PackageIdentity, Vec<IndexEntry>>,
}

impl IndexCache<'_> {
    fn versions(
        &mut self,
        identity: &PackageIdentity,
    ) -> Result<&[IndexEntry], crate::packages::registry::IndexError> {
        if !self.loaded.contains_key(identity) {
            let mut entries = self.source.versions(identity.registry_url(), identity.package())?;
            entries.sort_by(|left, right| left.version.cmp(&right.version));
            self.loaded.insert(identity.clone(), entries);
        }
        Ok(&self.loaded[identity])
    }
}

/// Resolves the registry requirements of a project by minimal version
/// selection.
///
/// The selected version of a package is the highest of the minimum versions
/// that the root and the selected versions of the packages that depend on it
/// require. The minimum of one requirement is the lowest published version
/// that satisfies it and is not yanked. Selection repeats until no selected
/// version changes: a selected version only rises, and every selected version
/// brings the dependencies of its own index line. When the selected version of
/// a package does not satisfy every requirement on it, the resolution fails
/// with a message that names both requirement paths.
///
/// The result is a function of `roots` and the content of the indexes alone:
/// no earlier lockfile or earlier resolution is an input, and the order the
/// indexes answer in does not matter.
///
/// REQ-PKG-0020, REQ-PKG-0021, REQ-PKG-0023, REQ-PKG-0024
pub fn resolve(
    roots: &[RootRequirement],
    source: &dyn IndexSource,
) -> Result<ResolvedGraph, ResolveError> {
    resolve_with_allowed_effects(roots, &AllowedEffects::none(), source)
}

/// Like [`resolve`], and rejects a selected version of a dependency whose
/// effect set is not within the dependency's allow-list (ADR-0139 rule R15).
/// The message names the package, the version and the effects that are not
/// allowed.
///
/// REQ-EFF-0002
pub fn resolve_with_allowed_effects(
    roots: &[RootRequirement],
    allowed: &AllowedEffects,
    source: &dyn IndexSource,
) -> Result<ResolvedGraph, ResolveError> {
    let roots = sorted_roots(roots);
    let mut cache = IndexCache { source, loaded: BTreeMap::new() };
    let mut selected: BTreeMap<PackageIdentity, IndexEntry> = BTreeMap::new();
    loop {
        let gathered = Gathered::walk(&roots, &selected);
        let mut changed = false;
        for (identity, requests) in &gathered.requests {
            let entry = choose(&mut cache, identity, requests, &gathered, &selected)?;
            let rises = selected.get(identity).is_none_or(|old| entry.version > old.version);
            if rises {
                selected.insert(identity.clone(), entry);
                changed = true;
            }
        }
        if !changed {
            return finish(&roots, allowed, &gathered, selected, &mut cache);
        }
    }
}

/// The version of `identity` the requests ask for: the highest of their
/// minimums.
///
/// REQ-PKG-0020, REQ-PKG-0023
fn choose(
    cache: &mut IndexCache<'_>,
    identity: &PackageIdentity,
    requests: &[Request],
    gathered: &Gathered,
    selected: &BTreeMap<PackageIdentity, IndexEntry>,
) -> Result<IndexEntry, ResolveError> {
    let context = Context { first: &gathered.first, selected };
    let entries = cache
        .versions(identity)
        .map_err(|error| context.index_failure(identity, &requests[0], &error))?;
    let mut highest: Option<&IndexEntry> = None;
    for request in requests {
        let minimum = lowest_published(entries, request)
            .ok_or_else(|| context.no_version(identity, request, entries))?;
        if highest.is_none_or(|current| minimum.version > current.version) {
            highest = Some(minimum);
        }
    }
    Ok(highest.cloned().expect("a package has at least one request"))
}

/// The lowest version that satisfies the request and is not yanked: a yanked
/// version is never selected.
///
/// REQ-PKG-0023
fn lowest_published<'a>(entries: &'a [IndexEntry], request: &Request) -> Option<&'a IndexEntry> {
    entries.iter().find(|entry| !entry.yanked && request.requirement.matches(&entry.version))
}

/// Checks every requirement against the selected versions and builds the
/// graph of the packages the root reaches.
///
/// REQ-PKG-0021
fn finish(
    roots: &[RootRequirement],
    allowed: &AllowedEffects,
    gathered: &Gathered,
    selected: BTreeMap<PackageIdentity, IndexEntry>,
    cache: &mut IndexCache<'_>,
) -> Result<ResolvedGraph, ResolveError> {
    let context = Context { first: &gathered.first, selected: &selected };
    for (identity, requests) in &gathered.requests {
        let version = &selected[identity].version;
        let Some(failing) = requests.iter().find(|request| !request.requirement.matches(version))
        else {
            continue;
        };
        let entries = cache.versions(identity).unwrap_or_default();
        let satisfied = || requests.iter().filter(|request| request.requirement.matches(version));
        let raising = satisfied()
            .find(|request| {
                lowest_published(entries, request).is_some_and(|lowest| &lowest.version == version)
            })
            .or_else(|| satisfied().next());
        return Err(context.conflict(identity, failing, raising, version));
    }
    check_allowed_effects(roots, allowed, &selected)?;
    Ok(build_graph(roots, gathered, &selected))
}

/// The selected version of each dependency with an allow-list may perform only
/// the effects of the list.
///
/// REQ-EFF-0002
fn check_allowed_effects(
    roots: &[RootRequirement],
    allowed: &AllowedEffects,
    selected: &BTreeMap<PackageIdentity, IndexEntry>,
) -> Result<(), ResolveError> {
    for root in roots {
        let Some(list) = allowed.list(&root.via, &root.local_name) else { continue };
        let identity = PackageIdentity::new(&root.registry_url, root.package.clone());
        let entry = &selected[&identity];
        let refused = entry
            .effects
            .iter()
            .filter(|effect| !list.contains(effect))
            .map(|effect| effect.name())
            .collect::<Vec<_>>();
        if refused.is_empty() {
            continue;
        }
        let names = list.iter().map(|effect| effect.name()).collect::<Vec<_>>().join(", ");
        let path =
            [vec!["root".to_owned()], root.via.clone(), vec![root.local_name.clone()]].concat();
        return Err(ResolveError::new(
            ResolveErrorKind::EffectNotAllowed,
            format!(
                "`{identity} {}` performs effects that dependency `{}` does not allow: {} (allowed: {}); {}",
                entry.version,
                root.local_name,
                refused.join(", "),
                if names.is_empty() { "none".to_owned() } else { names },
                path.join(" -> ")
            ),
        ));
    }
    Ok(())
}

fn build_graph(
    roots: &[RootRequirement],
    gathered: &Gathered,
    selected: &BTreeMap<PackageIdentity, IndexEntry>,
) -> ResolvedGraph {
    let packages = gathered
        .requests
        .keys()
        .map(|identity| {
            let entry = selected[identity].clone();
            let mut dependencies = entry
                .dependencies
                .iter()
                .map(|dependency| ResolvedEdge {
                    local_name: dependency.local_name.clone(),
                    target: dependency_identity(
                        dependency.registry.as_deref(),
                        &dependency.package,
                    ),
                })
                .collect::<Vec<_>>();
            dependencies.sort_by(|left, right| left.local_name.cmp(&right.local_name));
            ResolvedPackage { identity: identity.clone(), entry, dependencies }
        })
        .collect();
    let roots = roots
        .iter()
        .map(|root| RootEdge {
            via: root.via.clone(),
            edge: ResolvedEdge {
                local_name: root.local_name.clone(),
                target: PackageIdentity::new(&root.registry_url, root.package.clone()),
            },
        })
        .collect();
    ResolvedGraph { roots, packages }
}
