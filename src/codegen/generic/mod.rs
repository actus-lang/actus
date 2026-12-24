mod identity;
mod instances;
mod specializations;
mod type_names;
mod verb_body;
mod verbs;

#[cfg(test)]
mod tests;

pub(crate) use identity::specialized_symbol_bindings;
pub(crate) use instances::expand_generic_instances;
pub(in crate::codegen) use type_names::canonical_type_name;
pub(crate) use verbs::specialize_program;
