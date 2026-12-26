mod declarations;
mod literals;
mod registry;
mod validation;

pub(crate) use declarations::DeclaredTypes;
pub(in crate::semantic) use declarations::differing_names;
pub use registry::{SemanticType, TypeRegistry};
