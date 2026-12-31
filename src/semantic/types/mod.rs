mod declarations;
mod literals;
mod registry;
mod validation;

pub(crate) use declarations::DeclaredTypes;
pub(in crate::semantic) use declarations::{canonical_type_name, differing_names};
pub use registry::{SemanticType, TypeRegistry};
