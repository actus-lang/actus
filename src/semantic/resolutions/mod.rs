//! What the calls and the variants of a program name (ADR-0148, step M1). A body and the callee
//! that reaches it have one identity (REQ-CG-0089), and the analysis records at each call, each
//! constructor and each pattern of a variant what it names (REQ-CG-0090 to REQ-CG-0094).

mod callable;
mod faults;
#[cfg(test)]
mod faults_tests;
mod judged_bodies;
mod model;
mod reading;
#[cfg(test)]
mod recorded_tests;
mod recording;
mod signatures;
#[cfg(test)]
mod tests;

pub(in crate::semantic) use callable::performer_of;
pub use callable::{CallableId, MethodId};
pub(in crate::semantic) use faults::resolution_faults;
pub use faults::{BodyResolutions, ProgramResolutions, ResolutionFault, ResolutionFaultKind};
pub(crate) use judged_bodies::{JudgedBodies, JudgedBody};
pub use model::{
    Callee, ConsoleForm, ConsoleStream, LanguageAction, Resolution, ResolvedCall, ResolvedVariant,
};
pub(in crate::semantic) use recording::NamedCallee;
pub(crate) use signatures::DeclaredCallees;
