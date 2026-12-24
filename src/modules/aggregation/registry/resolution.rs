use crate::ast::{DeclarationId, DeclarationIdentity};

use super::super::validation::declarations_are_identical_without_spans;
use super::annotation::Scope;
use super::declarations::{DeclarationRegistry, Named, RegisteredDeclaration};

impl DeclarationRegistry {
    /// Whether `importer` imports the module that declares `provider` only for other names than
    /// `name`: a selection leaves every name out that it does not write.
    pub(super) fn leaves_out(&self, importer: &str, provider: DeclarationId, name: &str) -> bool {
        let module = provider.declaration_parts().map(|(_, module, _)| module);
        let imports = self.imports.get(importer).into_iter().flatten();
        let mut imports = imports.filter(|import| Some(import.path.as_str()) == module).peekable();
        imports.peek().is_some()
            && imports.all(|import| {
                !import.selected.is_empty() && !import.selected.iter().any(|item| item == name)
            })
    }

    /// Whether a program that opens the module `module_path`, or selects `name` of it, gets
    /// `name`: a private declaration is not offered, so it never stands before one that is.
    ///
    /// REQ-MOD-0026
    pub(super) fn offers(&self, module_path: &str, name: &str) -> bool {
        self.exports.get(module_path).is_none_or(|names| names.contains(name))
    }

    /// The module that the path `prefix` leads to in `module_path`: the one that an import binds
    /// under this name, whatever the paths of the other imports are, or the one with this path.
    ///
    /// REQ-MOD-0026
    pub(super) fn imported_module(&self, module_path: &str, prefix: Option<&str>) -> Option<&str> {
        let prefix = prefix?;
        let imports = self.imports.get(module_path)?;
        let binding = |import: &&crate::ast::ImportDecl| {
            import.alias.as_deref().or_else(|| import.path.rsplit("::").next()) == Some(prefix)
        };
        let bound = imports.iter().find(binding);
        bound
            .or_else(|| imports.iter().find(|import| import.path == prefix))
            .map(|import| import.path.as_str())
    }

    pub(crate) fn resolve(&self, module_path: &str, spelling: &str) -> Option<DeclarationIdentity> {
        self.resolve_id(module_path, spelling).map(|id| id.identity().clone())
    }

    /// What `spelling` names where a type is written: a type, also when a verb or a constant has
    /// the name too. A name that no type has may be the constant that a const generic argument
    /// names; any other name is kept as what it names, so the analysis says what it is.
    /// REQ-MOD-0031
    pub(crate) fn resolve_id(&self, module_path: &str, spelling: &str) -> Option<DeclarationId> {
        let names =
            |id: &DeclarationId| !matches!(id.identity(), DeclarationIdentity::Unknown { .. });
        let named = self.resolve_named(Named::Type, module_path, spelling)?;
        [Named::Constant, Named::Verb]
            .into_iter()
            .filter(|_| !names(&named))
            .find_map(|other| self.resolve_named(other, module_path, spelling).filter(names))
            .or(Some(named))
    }

    /// Cached resolution of `spelling` in `module_path` to an interned identity among the
    /// declarations that are named as `named`.
    pub(in crate::modules::aggregation::registry) fn resolve_named(
        &self,
        named: Named,
        module_path: &str,
        spelling: &str,
    ) -> Option<DeclarationId> {
        let cache_key = (named, module_path.to_owned(), spelling.to_owned());
        if let Some(cached) =
            self.resolution_cache.read().expect("resolution cache poisoned").get(&cache_key)
        {
            return *cached;
        }
        let resolved =
            self.resolve_uncached(named, module_path, spelling).map(DeclarationId::intern);
        self.resolution_cache
            .write()
            .expect("resolution cache poisoned")
            .insert(cache_key, resolved);
        resolved
    }

    /// What `spelling` names in `module_path`: the declaration that the module declares, imports
    /// or holds a copy of. REQ-CG-0049: a name that no declaration takes is builtin when the one
    /// list of the builtin names has it, so a type that the compiler makes by that name is the
    /// type a program names by writing it; every other name is unknown.
    fn resolve_uncached(
        &self,
        named: Named,
        module_path: &str,
        spelling: &str,
    ) -> Option<DeclarationIdentity> {
        let (prefix, short_name) =
            spelling.rsplit_once("::").map_or((None, spelling), |(p, n)| (Some(p), n));
        let imported_module = self.imported_module(module_path, prefix);
        let mut qualified = Vec::new();
        if let Some(owner) = imported_module.or(prefix) {
            self.append_indexed_candidates(named, owner, short_name, &mut qualified);
        } else {
            self.append_indexed_candidates(named, module_path, short_name, &mut qualified);
            if let Some(imports) = self.imports.get(module_path) {
                for import in imports.iter().filter(|import| {
                    (import.is_open || import.selected.iter().any(|name| name == short_name))
                        && self.offers(&import.path, short_name)
                }) {
                    self.append_indexed_candidates(named, &import.path, short_name, &mut qualified);
                }
            }
        }
        if qualified.is_empty()
            && named == Named::Type
            && prefix.is_none()
            && !crate::ast::language_declares_type(short_name)
            && let Some(provider) =
                self.copies.get(&(module_path.to_owned(), short_name.to_owned()))
        {
            return Some(provider.clone());
        }
        match qualified.as_slice() {
            [single] => Some(single.clone()),
            [first, rest @ ..]
                if rest.iter().all(|candidate| {
                    self.registered(named, first).kind == self.registered(named, candidate).kind
                        && self.identical_declarations(named, first, candidate)
                }) =>
            {
                Some(first.clone())
            }
            [] if named == Named::Type && crate::ast::names_builtin_type(spelling) => {
                Some(DeclarationIdentity::Builtin { name: spelling.to_owned() })
            }
            [] => Some(DeclarationIdentity::Unknown { spelling: spelling.to_owned() }),
            _ => Some(DeclarationIdentity::Unknown { spelling: spelling.to_owned() }),
        }
    }

    fn registered(&self, named: Named, identity: &DeclarationIdentity) -> &RegisteredDeclaration {
        self.declarations.get(&(named, identity.key())).expect("registered identity")
    }

    fn append_indexed_candidates(
        &self,
        named: Named,
        module_path: &str,
        name: &str,
        candidates: &mut Vec<DeclarationIdentity>,
    ) {
        let key = (module_path.to_owned(), name.to_owned());
        if let Some(indexed) = self.index.get(&key) {
            for identity in indexed {
                if self.declarations.contains_key(&(named, identity.key()))
                    && !candidates.contains(identity)
                {
                    candidates.push(identity.clone());
                }
            }
        }
    }

    fn identical_declarations(
        &self,
        named: Named,
        first: &DeclarationIdentity,
        second: &DeclarationIdentity,
    ) -> bool {
        let first_key = first.key();
        let second_key = second.key();
        let pair = if first_key <= second_key {
            (named, first_key, second_key)
        } else {
            (named, second_key, first_key)
        };
        if let Some(result) = self
            .identity_comparison_cache
            .read()
            .expect("identity comparison cache poisoned")
            .get(&pair)
            .copied()
        {
            return result;
        }
        let left = self.registered(named, first);
        let right = self.registered(named, second);
        let result =
            declarations_are_identical_without_spans(left.declaration(), right.declaration());
        self.identity_comparison_cache
            .write()
            .expect("identity comparison cache poisoned")
            .insert(pair, result);
        result
    }

    /// Whether a call of `spelling`, a name that is written with type arguments, constructs a
    /// type. The language constructs an `Array` and an `Arena` so (`Array[Int, 2]()`) and no
    /// other type, so the call of a generic verb with the name of a type is a call of the verb.
    /// REQ-MOD-0031
    pub(super) fn constructs_type(&self, module_path: &str, spelling: &str) -> bool {
        let verb = || self.verb_id(module_path, spelling).is_some();
        self.resolves_type(module_path, spelling)
            && (matches!(spelling, "Array" | "Arena") || !verb())
    }

    pub(crate) fn resolves_type(&self, module_path: &str, spelling: &str) -> bool {
        let Some(identity) = self.resolve(module_path, spelling) else { return false };
        if matches!(identity, DeclarationIdentity::Builtin { .. }) {
            return true;
        }
        self.declarations
            .get(&(Named::Type, identity.key()))
            .is_some_and(RegisteredDeclaration::is_type)
    }

    #[cfg(test)]
    pub(crate) fn resolve_type_name(
        &self,
        module_path: &str,
        type_name: &mut crate::ast::TypeName,
    ) {
        self.resolve_scoped_type_name(Scope::module(module_path), type_name);
    }

    /// Resolves one type spelling in `scope`: const literal, generic parameter
    /// of the declaration being annotated, then the module's declarations.
    pub(in crate::modules::aggregation::registry) fn resolve_scoped_type_name(
        &self,
        scope: Scope<'_>,
        type_name: &mut crate::ast::TypeName,
    ) {
        for argument in &mut type_name.arguments {
            self.resolve_scoped_type_name(scope, argument);
        }
        if type_name.resolved.is_some() {
            return;
        }
        type_name.resolved = if is_const_literal(&type_name.name) {
            Some(DeclarationId::intern(DeclarationIdentity::constant(&type_name.name)))
        } else if scope.generic_parameters.iter().any(|parameter| parameter.name == type_name.name)
        {
            Some(DeclarationId::intern(DeclarationIdentity::GenericParameter {
                owner: scope.generic_owner.to_owned(),
                name: type_name.name.clone(),
            }))
        } else {
            self.resolve_id(scope.module_path, &type_name.name)
        };
        if let Some(spelling) = type_name.resolved.and_then(|id| self.type_spelling(id)) {
            type_name.name = spelling;
        }
        self.fold_array_capacity(scope.module_path, type_name);
    }

    /// Canonical key of the generic declaration `name` that owns `parameters`.
    pub(in crate::modules::aggregation::registry) fn generic_owner(
        &self,
        scope: Scope<'_>,
        name: &str,
        parameters: &[crate::ast::GenericParam],
    ) -> String {
        if parameters.is_empty() {
            return String::new();
        }
        let registered = self
            .index
            .get(&(scope.module_path.to_owned(), name.to_owned()))
            .and_then(|identities| identities.first())
            .map(DeclarationIdentity::key);
        registered
            .or_else(|| self.resolve_id(scope.module_path, name).map(DeclarationId::key))
            .unwrap_or_else(|| {
                panic!(
                    "internal compiler error: generic declaration `{name}` is not registered in module `{}`",
                    scope.module_path
                )
            })
    }
}

fn is_const_literal(value: &str) -> bool {
    value.chars().next().is_some_and(|character| character.is_ascii_digit())
}
