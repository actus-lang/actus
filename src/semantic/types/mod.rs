mod declarations;
mod expressions;
mod literals;
mod registry;
mod validation;

pub(crate) use declarations::DeclaredTypes;
pub(in crate::semantic) use declarations::differing_names;
pub(in crate::semantic) use expressions::BlockValue;
pub use registry::{SemanticType, TypeRegistry};
