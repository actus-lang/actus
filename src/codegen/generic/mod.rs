mod identity;
mod specializations;
mod type_names;
mod verb_body;
mod verbs;

pub(crate) use identity::instances_of_verb;
pub(crate) use verbs::{expand_generic_instances, specialize_program, specialized_generic_name};
