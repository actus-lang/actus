//! How a type is named in a native symbol: by its declaration and its type arguments.

use crate::ast::decl::{DeclarationId, DeclarationIdentity, TypeName};

impl DeclarationId {
    /// The name in a native symbol of a type or a role that two modules declare, built
    /// from its identity; `None` for every other one, which a symbol names by
    /// its bare declaration name. `spelling`, how the program names a shared one, carries the
    /// module path its importer knows (`left::Header`), so a symbol is built
    /// from the canonical package and module instead.
    ///
    /// REQ-CG-0020
    pub(in crate::ast) fn shared_symbol_name(self, spelling: &str) -> Option<String> {
        let DeclarationIdentity::Declaration(path) = self.identity() else {
            return None;
        };
        let spelled = spelling.len() == path.module_path().len() + 2 + path.name().len()
            && spelling.starts_with(path.module_path())
            && spelling.ends_with(path.name())
            && spelling[path.module_path().len()..].starts_with("::");
        spelled.then(|| path.symbol_name())
    }
}

impl TypeName {
    /// [`DeclarationId::shared_symbol_name`] of the declaration that the type names.
    ///
    /// REQ-CG-0020
    pub fn shared_symbol_name(&self) -> Option<String> {
        self.resolved?.shared_symbol_name(&self.name)
    }

    /// Stable declaration-based name for ABI and runtime symbol contracts.
    /// REQ-CG-0012, REQ-CG-0020: a type that two modules declare is named by its
    /// identity, never by the alias an importer gave its package. REQ-TYPE-0089: a type argument
    /// is named with its role, so the performances for `Hold[Page]` and for `Hold[abs Page]` have
    /// symbols of their own.
    pub fn stable_symbol_name(&self) -> String {
        let identity = self.resolved.unwrap_or_else(|| {
            panic!("unresolved type `{}` reached stable symbol naming", self.name)
        });
        let shared = self.shared_symbol_name();
        let name = match (&shared, identity.identity()) {
            (Some(shared), _) => shared.as_str(),
            (None, DeclarationIdentity::Declaration(path)) => path.name(),
            (None, DeclarationIdentity::Builtin { name })
            | (None, DeclarationIdentity::GenericParameter { name, .. }) => name,
            (None, DeclarationIdentity::Const { value }) => value,
            (None, DeclarationIdentity::Unknown { spelling }) => spelling,
        };
        let argument_name = |argument: &Self| {
            format!("{}{}", argument.role_spelling(), argument.stable_symbol_name())
        };
        if self.arguments.is_empty() {
            return name.to_owned();
        }
        format!(
            "{}[{}]",
            name,
            self.arguments.iter().map(argument_name).collect::<Vec<_>>().join(",")
        )
    }
}
