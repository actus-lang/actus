use super::error::PublishError;
use crate::configuration::{PackageKind, PublishableManifest};
use crate::packages::identity::{PackageName, Version};
use crate::packages::registry::IndexEntry;

/// The manifest must be the package that is published: its name is the `<name>`
/// of the package, it is a library (`kind = "library"`, ADR-0140), and it depends
/// on no local package. A local (`path`)
/// package cannot be resolved by anyone else, so a published package names
/// registry packages only.
///
/// REQ-PKG-0053, REQ-PKG-0062
pub(super) fn check_manifest(
    manifest: &PublishableManifest,
    package: &PackageName,
) -> Result<(), PublishError> {
    if manifest.name != package.name() {
        return Err(PublishError::new(
            "package name",
            format!(
                "the manifest names the package `{}`, but `--package {package}` has the name `{}`",
                manifest.name,
                package.name()
            ),
        ));
    }
    if manifest.kind != PackageKind::Library {
        return Err(PublishError::new(
            "package kind",
            "a package published to a registry is a library, because others import it and a program has nothing to import; set `kind = \"library\"` in Actus.toml and make `src/lib.act` open the modules the package exports".to_owned(),
        ));
    }
    if !manifest.path_dependencies.is_empty() {
        let names =
            manifest.path_dependencies.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>();
        return Err(PublishError::new(
            "path dependency",
            format!(
                "the package depends on the local package(s) {}, which no one else can resolve; publish them to a registry and depend on them by `package` and `version`",
                names.join(", ")
            ),
        ));
    }
    require_repository(manifest)
}

/// A package that is published to a remote registry names its source
/// repository, so the registry can bind the package to it (ADR-0142 rule O8).
/// The form of the value is checked when the manifest is read.
///
/// REQ-PKG-0074
fn require_repository(manifest: &PublishableManifest) -> Result<(), PublishError> {
    if manifest.repository.is_some() {
        return Ok(());
    }
    Err(PublishError::new(
        "manifest",
        "`[package] repository` is needed to publish to a remote registry, so the registry can build the package from its source; add `repository = \"https://github.com/<account>/<repository>\"` to Actus.toml".to_owned(),
    ))
}

/// The version must not be published yet: a published version is never
/// changed.
///
/// REQ-PKG-0053
pub(super) fn check_version_is_new(
    entries: &[IndexEntry],
    package: &PackageName,
    version: &Version,
) -> Result<(), PublishError> {
    if entries.iter().any(|entry| &entry.version == version) {
        return Err(PublishError::new(
            "version",
            format!(
                "{package} {version} is already published, and a published version is never changed; raise `version` in Actus.toml"
            ),
        ));
    }
    Ok(())
}

/// A name that equals another name of the same owner once every `_` is removed
/// from both is refused, so look-alike names cannot be taken. The names of the
/// owner come from the registry's `owners/<owner>` file; the name of the
/// package itself is not a look-alike of itself.
///
/// REQ-PKG-0054
pub(super) fn check_look_alike(
    owner_names: &[String],
    package: &PackageName,
) -> Result<(), PublishError> {
    let squeezed = |name: &str| name.replace('_', "");
    let Some(existing) = owner_names
        .iter()
        .find(|name| name.as_str() != package.name() && squeezed(name) == squeezed(package.name()))
    else {
        return Ok(());
    };
    Err(PublishError::new(
        "look-alike name",
        format!(
            "`{}` equals the name `{existing}` of {} once `_` is removed; choose another name",
            package.name(),
            package.owner()
        ),
    ))
}
