use super::error::PublishError;
use super::index_state::ExistingIndex;
use crate::configuration::package_source_root;
use crate::package_identity::{PackageName, Version};
use crate::package_interface::{
    InterfaceChange, PackageInterface, change_step, compare_interfaces, package_interface,
    release_step, required_step,
};
use crate::registry::{ArchiveRequest, PackageFetcher, RegistryContext};

/// The interface check of ADR-0139 [R13]: the interface of the new version is
/// compared with that of the highest earlier version of the same major that is
/// not yanked, and the version must take the step the changes need. The first
/// version of a major has nothing to compare with.
///
/// REQ-PKG-0055
pub(super) fn check_interface(
    existing: &ExistingIndex,
    package: &PackageName,
    version: &Version,
    base_url: &str,
    new_interface: &PackageInterface,
    context: &RegistryContext,
) -> Result<(), PublishError> {
    let earlier = existing
        .entries
        .iter()
        .filter(|entry| !entry.yanked && entry.version.major == version.major)
        .filter(|entry| entry.version < *version)
        .max_by(|left, right| left.version.cmp(&right.version));
    let Some(earlier) = earlier else { return Ok(()) };
    let cache_root = context.cache_root().ok_or_else(|| {
        PublishError::new(
            "interface",
            "cannot find the package cache to read the earlier version: set ACTUS_HOME or HOME",
        )
    })?;
    let request = ArchiveRequest {
        registry_url: base_url,
        package,
        version: &earlier.version,
        checksum: &earlier.checksum,
    };
    let fetcher = PackageFetcher::new(cache_root, context.offline());
    let directory = fetcher
        .fetch(&request, &existing.reader)
        .map_err(|error| PublishError::new("interface", error.to_string()))?;
    let label = format!("{package} {}", earlier.version);
    let source_root = package_source_root(&directory, &label)
        .map_err(|error| PublishError::new("interface", error.to_string()))?;
    let earlier_interface = package_interface(&source_root).map_err(|error| {
        PublishError::new("interface", format!("cannot read the interface of {label}: {error}"))
    })?;
    let changes = compare_interfaces(&earlier_interface, new_interface);
    require_step(&changes, &earlier.version, version, package)
}

/// Whether the release from `earlier` to `version` is a big enough step for
/// `changes` (before 1.0 the steps shift one place); the refusal lists them.
///
/// REQ-PKG-0055
fn require_step(
    changes: &[InterfaceChange],
    earlier: &Version,
    version: &Version,
    package: &PackageName,
) -> Result<(), PublishError> {
    let needed = required_step(change_step(changes), earlier);
    let actual = release_step(earlier, version);
    if actual.is_some_and(|actual| actual >= needed) {
        return Ok(());
    }
    let list = changes.iter().map(|change| format!("  {change}")).collect::<Vec<_>>().join("\n");
    let step = format!("{needed:?}").to_lowercase();
    let advice = if needed == crate::package_interface::VersionStep::Major {
        "a breaking change needs a new major version".to_owned()
    } else {
        format!("raise the version of {package} by a {step} step or more")
    };
    Err(PublishError::new(
        "interface",
        format!(
            "{package} {version} changes the interface of {earlier} and needs a {step} step; {advice}. The changes:\n{list}"
        ),
    ))
}
