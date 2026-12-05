mod annotation;
mod annotation_types;
mod constructors;
mod declarations;
mod identity;
mod resolution;
mod token;

#[cfg(test)]
mod tests;

pub(crate) use declarations::DeclarationRegistry;
pub(crate) use identity::{
    ROOT_MODULE_PATH, STANDALONE_PACKAGE_IDENTITY, declaration_name, provider_declaration_id,
    standalone_module_path,
};
pub(crate) use token::RegistryToken;
