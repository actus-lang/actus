//! The public interface of a package and what changes to it mean
//! (ADR-0139 rules R12, R13, R14 and R15).
//!
//! The interface is read from the declarations a package exports, as the
//! module layer decides what is exported, from the compilation plan that
//! resolves every type to its canonical declaration identity (ADR-0108). It
//! has a canonical text, a `sha256:` hash of that text, the effect set of its
//! verbs, and a comparison with an earlier interface that says which version
//! step the change needs. The module depends on the module layer and on
//! nothing of the registry or the configuration; both use it, and the caller
//! hands it the resolver of the package's configuration.

mod canonical;
mod diff;
mod extract;
mod model;
mod render;
mod step;
#[cfg(test)]
mod tests;

pub use diff::{ChangeKind, InterfaceChange, change_step, compare_interfaces};
pub use extract::{InterfaceError, package_effect_set, resolved_package_interface};
pub use model::{
    FieldSignature, InterfaceItem, ItemShape, MethodSignature, PackageInterface, ParamSignature,
    VariantSignature, VerbSignature,
};
pub use step::{VersionStep, release_step, required_step};
