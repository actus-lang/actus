mod access;
mod arena_holders;
mod assignment;
mod literals;
mod registry;
mod roles;
mod type_resolution;
mod typing;

pub(crate) use access::canonical_type_name;
pub(in crate::semantic) use access::root_binding;
pub(in crate::semantic) use registry::reject_types_of_one_name;
