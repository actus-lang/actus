use super::declarations::DeclarationRegistry;
use crate::ast::{DeclarationIdentity, TopLevelDecl};

pub(crate) const ROOT_MODULE_PATH: &str = "<root>";
pub(crate) const STANDALONE_PACKAGE_IDENTITY: &str = "<standalone>";

pub(crate) fn standalone_module_path() -> &'static str {
    ROOT_MODULE_PATH
}

impl DeclarationRegistry {
    /// Interned identities of the declarations of one program, by name.
    /// Code generation uses this to name a program's own declarations; it
    /// neither copies the program nor resolves spellings.
    pub(crate) fn declaration_ids(
        package: &str,
        module_path: &str,
        program: &crate::ast::Program,
    ) -> std::collections::BTreeMap<String, crate::ast::DeclarationId> {
        program
            .declarations
            .iter()
            .filter_map(declaration_name)
            .map(|name| {
                let identity = DeclarationIdentity::Declaration(crate::ast::DeclarationPath::new(
                    super::RegistryToken::new(),
                    package,
                    module_path,
                    name,
                ));
                (name.to_owned(), crate::ast::DeclarationId::intern(identity))
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn identity_for(
        &self,
        module_path: &str,
        name: &str,
    ) -> Option<DeclarationIdentity> {
        self.index
            .get(&(module_path.to_owned(), name.to_owned()))
            .and_then(|identities| identities.first().cloned())
    }
}

pub(crate) fn declaration_name(declaration: &TopLevelDecl) -> Option<&str> {
    match declaration {
        TopLevelDecl::Struct(value) => Some(&value.name),
        TopLevelDecl::Enum(value) => Some(&value.name),
        TopLevelDecl::Pack(value) => Some(&value.name),
        TopLevelDecl::Role(value) => Some(&value.name),
        TopLevelDecl::Verb(value) => Some(&value.name),
        TopLevelDecl::ExternalVerb(value) => Some(&value.name),
        TopLevelDecl::Constant(value) => Some(&value.name),
        TopLevelDecl::Serialize(value) => Some(&value.name),
        TopLevelDecl::Perform(_) | TopLevelDecl::Import(_) | TopLevelDecl::OpenSibling(_) => None,
    }
}

/// The interned identity of the declaration `name` of a module, which the
/// aggregation stamps on the types it copies (REQ-TYPE-0025).
pub(crate) fn provider_declaration_id(
    package: &str,
    module_path: &str,
    dependency_key_segments: usize,
    name: &str,
) -> crate::ast::DeclarationId {
    crate::ast::DeclarationId::intern(DeclarationIdentity::Declaration(
        crate::ast::DeclarationPath::new(super::RegistryToken::new(), package, module_path, name)
            .under_dependency_key(dependency_key_segments),
    ))
}

/// The identity a struct, enum, pack or role declaration carries, if any.
pub(crate) fn declared_identity(declaration: &TopLevelDecl) -> Option<crate::ast::DeclarationId> {
    match declaration {
        TopLevelDecl::Struct(value) => value.identity,
        TopLevelDecl::Enum(value) => value.identity,
        TopLevelDecl::Pack(value) => value.identity,
        TopLevelDecl::Role(value) => value.identity,
        _ => None,
    }
}
