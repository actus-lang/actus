mod access;
mod arena_holders;
mod assignment;
mod literals;
mod registry;
mod roles;
mod type_resolution;
mod typing;

pub(in crate::semantic) use access::root_binding;
pub(in crate::semantic) use registry::reject_types_of_one_name;
