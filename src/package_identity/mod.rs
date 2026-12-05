//! The identity of a package, shared by the manifests and the registry: its
//! full name, its versions and the requirements on them, and the runtime
//! profile it declares.
//!
//! This module depends on neither `configuration` nor `registry`; both of them
//! depend on it (ADR-0139, AGENTS.md section 7).

mod package_name;
mod runtime_profile;
mod version;
mod version_requirement;

pub use package_name::{PackageName, is_module_name};
pub use runtime_profile::RuntimeProfile;
pub use version::{PreReleaseIdentifier, Version, VersionError};
pub use version_requirement::VersionConstraint;
