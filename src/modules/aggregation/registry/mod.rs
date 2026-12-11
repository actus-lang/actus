mod annotation;
mod annotation_types;
mod constant_values;
mod constructors;
mod declarations;
mod identity;
mod resolution;
mod spelling;
mod token;

#[cfg(test)]
mod constant_value_tests;
#[cfg(test)]
mod tests;

pub(crate) use declarations::DeclarationRegistry;
pub(crate) use identity::{
    ROOT_MODULE_PATH, STANDALONE_PACKAGE_IDENTITY, declaration_name, declared_identity,
    provider_declaration_id, standalone_module_path,
};
pub(in crate::modules::aggregation) use resolution::names_a_language_type;
pub(crate) use token::RegistryToken;
