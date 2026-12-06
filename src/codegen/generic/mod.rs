mod identity;
mod specializations;
mod type_names;
mod verb_body;
mod verbs;

#[cfg(test)]
mod tests;

pub(crate) use identity::specialized_symbol_bindings;
pub(crate) use verbs::{expand_generic_instances, specialize_program};
