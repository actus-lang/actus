use serde_json::json;

use crate::configuration::PublishableManifest;
use crate::packages::identity::{PackageName, Version};
use crate::packages::interface::PackageInterface;

/// The index line of the new version, one JSON object with its fields in
/// alphabetical order so the line is the same each time it is written:
/// `compiler`, `dependencies`, `description` (only when the manifest has one),
/// `effects`, `interface`, `name`, `runtime`, `sha256`, `version` and `yanked`.
///
/// REQ-PKG-0056, REQ-PKG-0083
pub(super) fn index_line(
    package: &PackageName,
    manifest: &PublishableManifest,
    compiler: &Version,
    archive_checksum: &str,
    interface: &PackageInterface,
) -> String {
    let dependencies = manifest
        .dependencies
        .iter()
        .map(|dependency| {
            let mut edge = json!({
                "name": dependency.local_name,
                "package": dependency.package,
                "requirement": dependency.requirement,
            });
            if let Some(registry) = &dependency.registry {
                edge["registry"] = json!(registry);
            }
            edge
        })
        .collect::<Vec<_>>();
    let effects =
        interface.effect_set().iter().map(|effect| effect.name().to_owned()).collect::<Vec<_>>();
    let compiler = manifest.minimum_compiler.as_ref().unwrap_or(compiler);
    let mut line = json!({
        "name": package.to_string(),
        "version": manifest.version.to_string(),
        "sha256": archive_checksum,
        "compiler": compiler.to_string(),
        "runtime": manifest.runtime.to_string(),
        "dependencies": dependencies,
        "effects": effects,
        "interface": interface.hash(),
        "yanked": false,
    });
    if let Some(description) = &manifest.description {
        line["description"] = json!(description);
    }
    line.to_string()
}
