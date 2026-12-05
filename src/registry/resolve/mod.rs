//! Resolving the registry dependencies of a project (ADR-0139 rules R2, R7
//! and R9).
//!
//! [`resolve`] takes the registry requirements of the root manifest and of its
//! local packages (collected from the manifests by the configuration), the
//! content of the registry indexes through an [`IndexSource`], and the
//! versions an `Actus.lock` already names. It returns one selected version per
//! package, chosen by minimal version selection, or the requirements that
//! cannot meet.

mod allowed_effects;
mod error;
mod explain;
mod gather;
mod graph;
mod root_requirement;
mod selection;
mod source;

pub use allowed_effects::AllowedEffects;
pub use error::{ResolveError, ResolveErrorKind};
pub use graph::{PackageIdentity, ResolvedEdge, ResolvedGraph, ResolvedPackage, RootEdge};
pub use root_requirement::RootRequirement;
pub use selection::{resolve, resolve_with_allowed_effects};
pub use source::{IndexSource, OfflineIndexSource, ReaderIndexSource};
