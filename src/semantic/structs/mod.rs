mod access;
mod arena_holders;
mod assignment;
mod literals;
mod registry;
mod roles;
mod type_resolution;
mod typing;

pub(crate) use access::canonical_type_name;
pub(in crate::semantic) use roles::is_scalar_view_type;
