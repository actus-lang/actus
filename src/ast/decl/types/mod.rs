mod equality;
mod interning;
mod keys;
mod model;
mod symbol_names;

pub use interning::{HeldType, Holding, TypeId, UninternedType};
pub(crate) use keys::{
    TypeNameParseMode, copy_source_spans, parse_type_name_key, parse_type_name_with_mode,
};
pub use keys::{decode_type_key, encode_type_key};
pub(crate) use model::returns_value;
pub use model::{
    DeclarationIdentity, GenericParam, GenericParamKind, ReturnAccess, ReturnType, Role,
    TypeIdentity, TypeName,
};
