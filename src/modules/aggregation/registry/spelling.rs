//! The identity and the spelling of a type declaration (REQ-TYPE-0025, REQ-TYPE-0026).

use crate::ast::{DeclarationId, DeclarationIdentity};

use super::declarations::DeclarationRegistry;

impl DeclarationRegistry {
    /// REQ-TYPE-0025: the identity of the struct, enum, pack or role `name` that
    /// the module of `scope` declares, found by the module and the name alone so
    /// an opened import of the same name cannot make it ambiguous. The program
    /// of a unit plan is registered as the root module, so a name that the module
    /// does not hold is looked up there.
    pub(super) fn type_id(
        &self,
        scope: super::annotation::Scope<'_>,
        name: &str,
    ) -> Option<DeclarationId> {
        [scope.module_path, super::ROOT_MODULE_PATH].into_iter().find_map(|module_path| {
            let identities = self.index.get(&(module_path.to_owned(), name.to_owned()))?;
            identities
                .iter()
                .find(|identity| {
                    self.declarations.get(&identity.key()).is_some_and(|registered| {
                        matches!(registered.kind.as_str(), "struct" | "enum" | "pack" | "role")
                    })
                })
                .map(|identity| DeclarationId::intern(identity.clone()))
        })
    }

    /// REQ-TYPE-0026, REQ-TYPE-0027: the name the analysis, the code generation and the
    /// diagnostics give the type `identity` declares: its bare name when the
    /// build holds one type of that name, and `<module path>::<name>` when two
    /// or more do. The program's own types (the root module) keep their bare
    /// name, and so does a copy of a declaration into the program. A type with the
    /// name of a type of the language is always spelled by its module path, so it is
    /// never taken for that type. Two spellings of one declaration, a binding, an
    /// alias or a facade, are one spelling.
    pub(super) fn type_spelling(&self, identity: DeclarationId) -> Option<String> {
        let DeclarationIdentity::Declaration(path) = identity.identity() else { return None };
        let registered = self.declarations.get(identity.canonical_key())?;
        if !registered.is_type() && registered.kind != "role" {
            return None;
        }
        let shared = self.type_homes.get(path.name()).is_some_and(|homes| homes.len() > 1);
        let own = path.module_path() == super::ROOT_MODULE_PATH;
        Some(if (shared && !own) || names_a_language_type(path.name()) {
            format!("{}::{}", path.module_path(), path.name())
        } else {
            path.name().to_owned()
        })
    }
}

/// Whether `name` is the name of a type that the compiler declares itself.
fn names_a_language_type(name: &str) -> bool {
    name != "Box" && super::resolution::is_builtin_name(name)
}
