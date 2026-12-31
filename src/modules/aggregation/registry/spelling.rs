//! The identity and the spelling of a type declaration (REQ-TYPE-0025, REQ-TYPE-0026).

use crate::ast::{DeclarationId, DeclarationIdentity};

use super::declarations::{DeclarationRegistry, Named};

impl DeclarationRegistry {
    /// REQ-TYPE-0025: the identity of the struct, enum, pack or role `name` that
    /// the module of `scope` declares.
    pub(super) fn type_id(
        &self,
        scope: super::annotation::Scope<'_>,
        name: &str,
    ) -> Option<DeclarationId> {
        self.declared_id(Named::Type, scope, name)
    }

    /// The identity of the declaration `name` that the module of `scope` has among the
    /// declarations that are named as `named`, found by the module and the name alone so
    /// an opened import of the same name cannot make it ambiguous. The program
    /// of a unit plan is registered as the root module, so a name that the module
    /// does not hold is looked up there.
    /// REQ-CG-0089
    pub(super) fn declared_id(
        &self,
        named: Named,
        scope: super::annotation::Scope<'_>,
        name: &str,
    ) -> Option<DeclarationId> {
        [scope.module_path, super::ROOT_MODULE_PATH].into_iter().find_map(|module_path| {
            let identities = self.index.get(&(module_path.to_owned(), name.to_owned()))?;
            identities
                .iter()
                .find(|identity| self.declarations.contains_key(&(named, identity.key())))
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
        self.declarations.get(&(Named::Type, identity.canonical_key().to_owned()))?;
        let shared = self.type_homes.get(path.name()).is_some_and(|homes| homes.len() > 1);
        let own = path.module_path() == super::ROOT_MODULE_PATH;
        Some(if (shared && !own) || crate::ast::language_declares_type(path.name()) {
            format!("{}::{}", path.module_path(), path.name())
        } else {
            path.name().to_owned()
        })
    }
}
