mod boxed;
mod builtin_types;
mod declared_types;
mod intrinsic;
mod status;
#[cfg(test)]
mod tests;

pub use boxed::BOXED_TYPE_NAME;
pub use builtin_types::{
    BuiltinType, BuiltinTypeSpec, PrimitiveType, lookup_builtin_type, primitive_type,
};
pub(crate) use builtin_types::{names_scalar_type, names_value_type};
pub use declared_types::LanguageEnum;
pub(crate) use declared_types::{
    is_type_constructor_callee, language_declares_type, names_builtin_type,
};
pub use intrinsic::{
    IntrinsicKind, IntrinsicSpec, IntrinsicVerb, explicit_discard_operand, is_flush_call,
    lookup_call_intrinsic, lookup_intrinsic,
};
pub use status::RegistryStatus;
