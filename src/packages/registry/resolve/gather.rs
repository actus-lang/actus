use std::collections::{BTreeMap, VecDeque};

use super::graph::{PackageIdentity, dependency_identity};
use super::root_requirement::RootRequirement;
use crate::packages::identity::VersionConstraint;
use crate::packages::registry::IndexEntry;

/// Where a requirement comes from.
#[derive(Clone, Debug)]
pub(super) enum Origin {
    /// The root manifest, or the local package at the end of `via`.
    Root { via: Vec<String> },
    /// The selected version of a registry package.
    Package { parent: PackageIdentity },
}

/// One requirement on a package.
#[derive(Clone, Debug)]
pub(super) struct Request {
    pub(super) origin: Origin,
    pub(super) requirement: VersionConstraint,
}

/// Every requirement on every package reachable from the root through the
/// selected versions, in the order a breadth-first walk finds them, and for
/// each package the origin of the first requirement that reached it, which is
/// the shortest path from the root.
pub(super) struct Gathered {
    pub(super) requests: BTreeMap<PackageIdentity, Vec<Request>>,
    pub(super) first: BTreeMap<PackageIdentity, Origin>,
}

impl Gathered {
    /// REQ-PKG-0020
    pub(super) fn walk(
        roots: &[RootRequirement],
        selected: &BTreeMap<PackageIdentity, IndexEntry>,
    ) -> Self {
        let mut gathered = Self { requests: BTreeMap::new(), first: BTreeMap::new() };
        let mut queue = VecDeque::new();
        for root in roots {
            let identity = PackageIdentity::new(&root.registry_url, root.package.clone());
            let origin = Origin::Root { via: root.via.clone() };
            gathered.add(identity, origin, root.requirement.clone(), &mut queue);
        }
        while let Some(identity) = queue.pop_front() {
            let Some(entry) = selected.get(&identity) else { continue };
            let mut dependencies = entry.dependencies.iter().collect::<Vec<_>>();
            dependencies.sort_by(|left, right| left.local_name.cmp(&right.local_name));
            for dependency in dependencies {
                let target =
                    dependency_identity(dependency.registry.as_deref(), &dependency.package);
                let origin = Origin::Package { parent: identity.clone() };
                gathered.add(target, origin, dependency.requirement.clone(), &mut queue);
            }
        }
        gathered
    }

    fn add(
        &mut self,
        identity: PackageIdentity,
        origin: Origin,
        requirement: VersionConstraint,
        queue: &mut VecDeque<PackageIdentity>,
    ) {
        if !self.first.contains_key(&identity) {
            self.first.insert(identity.clone(), origin.clone());
            queue.push_back(identity.clone());
        }
        self.requests.entry(identity).or_default().push(Request { origin, requirement });
    }
}

/// The roots in the order resolution reads them: by the path packages they
/// are declared in, then by local name.
pub(super) fn sorted_roots(roots: &[RootRequirement]) -> Vec<RootRequirement> {
    let mut sorted = roots.to_vec();
    sorted
        .sort_by(|left, right| (&left.via, &left.local_name).cmp(&(&right.via, &right.local_name)));
    sorted
}
