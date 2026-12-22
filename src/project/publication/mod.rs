//! Publishing a package to a registry (ADR-0139 rules R3, R11, R13, R16 and
//! R17).
//!
//! Phase 1 uploads nothing. [`publish_package`] checks a package against the
//! rules of the registry and writes a directory that is ready to become a pull
//! request to the index repository: the index file of the package with its new
//! line, the names file of the owner, and the archive at the path the registry's
//! `dl` template names.

mod compatibility;
mod error;
mod gates;
mod index_line;
mod index_state;
mod output;
mod publish;
mod rules;
mod source;
mod version_interfaces;

pub use error::PublishError;
pub use gates::{GateRunner, ProcessGates};
pub use publish::{PublishReport, PublishRequest, publish_package};
pub use version_interfaces::published_version_interface;
