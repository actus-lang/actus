//! What a path dependency must be (ADR-0141 D8): a library package that is not the
//! standard library of the compiler. The checks run when the dependency graph is
//! built, so `check`, `lock`, the language server and the MCP server report the
//! same failure on `Actus.toml`.

use std::fs;
use std::path::Path;

use crate::configuration::ConfigurationError;
use crate::configuration::manifest::{ActusManifest, source_root};
use crate::configuration::types::PackageKind;

/// The message for the key `std`, which `runtime = "std"` makes a reserved name.
pub(in crate::configuration) const STD_KEY_MESSAGE: &str = "dependency alias `std` conflicts with the builtin standard library; `runtime = \"std\"` supplies `std::<module>`";

/// REQ-PKG-0072: the standard library of the compiler is no dependency of a
/// manifest; `runtime = "std"` supplies its modules as `std::<module>`. The key
/// `std` gets the message of the reserved name.
pub(super) fn reject_compiler_owned_std(
    name: &str,
    relative_path: &str,
    dependency_manifest: &Path,
    compiler_std_manifest: Option<&Path>,
) -> Result<(), ConfigurationError> {
    let Some(compiler_std_manifest) = compiler_std_manifest else { return Ok(()) };
    if fs::canonicalize(dependency_manifest).ok().as_deref() != Some(compiler_std_manifest) {
        return Ok(());
    }
    if name == "std" {
        return Err(ConfigurationError::new(STD_KEY_MESSAGE.to_owned()));
    }
    Err(ConfigurationError::new(format!(
        "dependency `{name}`: the package at `{relative_path}` is the standard library of the compiler, which needs no entry: `runtime = \"std\"` supplies `std::<module>`"
    )))
}

/// REQ-PKG-0071: a path dependency is a library package. A dependency names a
/// package as a whole, and `import <key>;` reaches the root file of a library,
/// which opens its modules, so a package that is no library, or that has no root
/// file, offers nothing for the key to reach.
pub(super) fn require_library(
    name: &str,
    relative_path: &str,
    child: &ActusManifest,
    package_root: &Path,
) -> Result<(), ConfigurationError> {
    let kind = PackageKind::from_manifest_value(child.package.kind.as_deref())?;
    let root_file = source_root(child, package_root).join(PackageKind::Library.root_file_name());
    let mut missing = Vec::new();
    if kind != PackageKind::Library {
        missing.push("declare `kind = \"library\"` in its `[package]`".to_owned());
    }
    if !root_file.is_file() {
        let shown = slash_separated(root_file.strip_prefix(package_root).unwrap_or(&root_file));
        missing.push(format!("add the root file `{shown}` that opens its modules"));
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(ConfigurationError::new(format!(
        "dependency `{name}`: the package at `{relative_path}` is not a library, so `import {name};` has nothing to reach: a dependency names a package as a whole, and a library package opens its modules in its root file (ADR-0140); {}",
        missing.join(" and ")
    )))
}

/// A package-relative path as a diagnostic writes it: its parts joined with `/` on
/// every platform, as the dependency path is written in the manifest, so the message
/// is the same on Windows as elsewhere.
pub(in crate::configuration) fn slash_separated(path: &Path) -> String {
    path.components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}
