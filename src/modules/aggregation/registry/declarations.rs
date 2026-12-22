use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use crate::ast::{DeclarationId, DeclarationIdentity, DeclarationPath, Program, TopLevelDecl};

use super::super::plan::ModuleCompilationPlan;
use super::super::unit::ModuleUnit;
use super::super::validation::{declarations_are_identical_without_spans, export_identity};

type ResolutionCache = Arc<RwLock<BTreeMap<(String, String), Option<DeclarationId>>>>;
type IdentityComparisonCache = Arc<RwLock<BTreeMap<(String, String), bool>>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RegisteredDeclaration {
    identity: DeclarationIdentity,
    pub(in crate::modules::aggregation::registry) kind: String,
    source: Arc<Program>,
    declaration_index: usize,
}

impl RegisteredDeclaration {
    pub(crate) fn is_type(&self) -> bool {
        matches!(self.kind.as_str(), "struct" | "enum" | "pack")
    }

    pub(in crate::modules::aggregation::registry) fn declaration(&self) -> &TopLevelDecl {
        self.source.declarations.get(self.declaration_index).expect("registered declaration index")
    }
}

#[derive(Clone, Debug, Default)]
pub struct DeclarationRegistry {
    pub(in crate::modules::aggregation::registry) declarations:
        BTreeMap<String, RegisteredDeclaration>,
    pub(in crate::modules::aggregation::registry) imports:
        BTreeMap<String, Vec<crate::ast::ImportDecl>>,
    pub(in crate::modules::aggregation::registry) index:
        BTreeMap<(String, String), Vec<DeclarationIdentity>>,
    /// The simple names of every registered enum, whichever module declares it.
    pub(in crate::modules::aggregation::registry) enum_names: std::collections::BTreeSet<String>,
    /// The identity keys of the declarations each bare type name has, copies
    /// excluded (REQ-TYPE-0026). A name with two keys is shared by two types.
    pub(in crate::modules::aggregation::registry) type_homes:
        BTreeMap<String, std::collections::BTreeSet<String>>,
    /// The names that each module exports. A module that is not here offers every name that it
    /// declares to a program that opens it: it is a module that a test belongs to.
    pub(in crate::modules::aggregation::registry) exports:
        BTreeMap<String, std::collections::BTreeSet<String>>,
    /// The types that a program holds as copies of the declarations of other modules (ADR-0141),
    /// by the module of the program and the name: the declaration each copy stands for.
    pub(in crate::modules::aggregation::registry) copies:
        BTreeMap<(String, String), DeclarationIdentity>,
    pub(in crate::modules::aggregation::registry) resolution_cache: ResolutionCache,
    pub(in crate::modules::aggregation::registry) identity_comparison_cache:
        IdentityComparisonCache,
}

impl PartialEq for DeclarationRegistry {
    fn eq(&self, other: &Self) -> bool {
        self.declarations == other.declarations
            && self.imports == other.imports
            && self.index == other.index
    }
}

impl Eq for DeclarationRegistry {}

impl DeclarationRegistry {
    /// Resolves parser-only programs that have no manifest or module resolver.
    /// `standalone` is the documented package identity for this tooling path.
    pub(crate) fn resolve_standalone(program: &mut crate::ast::Program) -> Self {
        let mut registry = Self::default();
        registry.register_program(
            super::STANDALONE_PACKAGE_IDENTITY,
            super::ROOT_MODULE_PATH,
            program,
        );
        registry.annotate_program_headers(super::ROOT_MODULE_PATH, program);
        registry
    }

    pub(crate) fn from_plan_with_session(
        plan: &ModuleCompilationPlan,
        session: Option<&crate::session::CompilationSession>,
    ) -> Self {
        let mut registry = Self::default();
        registry.register_program(plan.package_identity(), super::ROOT_MODULE_PATH, plan.caller());
        for unit in plan.units() {
            if let Some(session) = session {
                let key = unit_declaration_key(plan, unit);
                let view = session.unit_declarations(key, || Self::from_unit(unit));
                registry.merge_from(&view);
            } else {
                registry.register_unit(unit);
            }
        }
        registry.exports.retain(|module_path, _| !plan.is_friend(module_path));
        registry
    }

    pub(crate) fn from_unit(unit: &ModuleUnit) -> Self {
        let mut registry = Self::default();
        registry.register_unit(unit);
        registry
    }

    pub(crate) fn merge_from(&mut self, other: &Self) {
        for (key, declaration) in &other.declarations {
            self.declarations.entry(key.clone()).or_insert_with(|| declaration.clone());
        }
        for (module, imports) in &other.imports {
            self.imports.entry(module.clone()).or_default().extend(imports.iter().cloned());
        }
        self.enum_names.extend(other.enum_names.iter().cloned());
        for (name, homes) in &other.type_homes {
            self.type_homes.entry(name.clone()).or_default().extend(homes.iter().cloned());
        }
        self.exports.extend(other.exports.iter().map(|(key, names)| (key.clone(), names.clone())));
        for (key, identities) in &other.index {
            let target = self.index.entry(key.clone()).or_default();
            for identity in identities {
                if !target.contains(identity) {
                    target.push(identity.clone());
                }
            }
        }
    }

    pub(crate) fn resolve(&self, module_path: &str, spelling: &str) -> Option<DeclarationIdentity> {
        self.resolve_id(module_path, spelling).map(|id| id.identity().clone())
    }

    /// Cached `(module, spelling)` resolution to an interned identity.
    pub(crate) fn resolve_id(&self, module_path: &str, spelling: &str) -> Option<DeclarationId> {
        let cache_key = (module_path.to_owned(), spelling.to_owned());
        if let Some(cached) =
            self.resolution_cache.read().expect("resolution cache poisoned").get(&cache_key)
        {
            return *cached;
        }
        let resolved = self.resolve_uncached(module_path, spelling).map(DeclarationId::intern);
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
    fn resolve_uncached(&self, module_path: &str, spelling: &str) -> Option<DeclarationIdentity> {
        let (prefix, short_name) =
            spelling.rsplit_once("::").map_or((None, spelling), |(p, n)| (Some(p), n));
        let imported_module = self.imported_module(module_path, prefix);
        let mut qualified = Vec::new();
        if let Some(owner) = imported_module.or(prefix) {
            self.append_indexed_candidates(owner, short_name, &mut qualified);
        } else {
            self.append_indexed_candidates(module_path, short_name, &mut qualified);
            if let Some(imports) = self.imports.get(module_path) {
                for import in imports.iter().filter(|import| {
                    (import.is_open || import.selected.iter().any(|name| name == short_name))
                        && self.offers(&import.path, short_name)
                }) {
                    self.append_indexed_candidates(&import.path, short_name, &mut qualified);
                }
            }
        }
        if qualified.is_empty()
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
                    let left = self.declarations.get(&first.key()).expect("registered identity");
                    let right =
                        self.declarations.get(&candidate.key()).expect("registered identity");
                    left.kind == right.kind && self.identical_declarations(first, candidate)
                }) =>
            {
                Some(first.clone())
            }
            [] if crate::ast::names_builtin_type(spelling) => {
                Some(DeclarationIdentity::Builtin { name: spelling.to_owned() })
            }
            [] => Some(DeclarationIdentity::Unknown { spelling: spelling.to_owned() }),
            _ => Some(DeclarationIdentity::Unknown { spelling: spelling.to_owned() }),
        }
    }

    fn append_indexed_candidates(
        &self,
        module_path: &str,
        name: &str,
        candidates: &mut Vec<DeclarationIdentity>,
    ) {
        let key = (module_path.to_owned(), name.to_owned());
        if let Some(indexed) = self.index.get(&key) {
            for identity in indexed {
                if !candidates.contains(identity) {
                    candidates.push(identity.clone());
                }
            }
        }
    }

    fn identical_declarations(
        &self,
        first: &DeclarationIdentity,
        second: &DeclarationIdentity,
    ) -> bool {
        let first_key = first.key();
        let second_key = second.key();
        let pair = if first_key <= second_key {
            (first_key.clone(), second_key.clone())
        } else {
            (second_key.clone(), first_key.clone())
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
        let left = self.declarations.get(&first_key).expect("registered identity");
        let right = self.declarations.get(&second_key).expect("registered identity");
        let result =
            declarations_are_identical_without_spans(left.declaration(), right.declaration());
        self.identity_comparison_cache
            .write()
            .expect("identity comparison cache poisoned")
            .insert(pair, result);
        result
    }

    pub(crate) fn resolves_type(&self, module_path: &str, spelling: &str) -> bool {
        let Some(identity) = self.resolve(module_path, spelling) else { return false };
        if matches!(identity, DeclarationIdentity::Builtin { .. }) {
            return true;
        }
        self.declarations.get(&identity.key()).is_some_and(RegisteredDeclaration::is_type)
    }

    #[cfg(test)]
    pub(crate) fn resolve_type_name(
        &self,
        module_path: &str,
        type_name: &mut crate::ast::TypeName,
    ) {
        self.resolve_scoped_type_name(super::annotation::Scope::module(module_path), type_name);
    }

    /// Resolves one type spelling in `scope`: const literal, generic parameter
    /// of the declaration being annotated, then the module's declarations.
    pub(in crate::modules::aggregation::registry) fn resolve_scoped_type_name(
        &self,
        scope: super::annotation::Scope<'_>,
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
        self.fold_array_capacity(type_name);
    }

    /// Canonical key of the generic declaration `name` that owns `parameters`.
    pub(in crate::modules::aggregation::registry) fn generic_owner(
        &self,
        scope: super::annotation::Scope<'_>,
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

    fn register_unit(&mut self, unit: &ModuleUnit) {
        let exported = unit.exports().symbols.iter().map(|symbol| symbol.name.clone());
        self.exports.insert(unit.identity().module_path().to_owned(), exported.collect());
        self.register_program_under_key(
            unit.identity().package(),
            unit.identity().module_path(),
            unit.identity().dependency_key_segments(),
            unit.implementation(),
        );
    }

    /// Registers the declarations of a module of the root package or of the
    /// standard library.
    pub(in crate::modules::aggregation::registry) fn register_program(
        &mut self,
        package: &str,
        module_path: &str,
        program: &crate::ast::Program,
    ) {
        self.register_program_under_key(package, module_path, 0, program);
    }

    /// Registers the declarations of the module `module_path` of `package`, whose
    /// first `dependency_key_segments` path segments are the key of a dependency
    /// (REQ-PKG-0070).
    fn register_program_under_key(
        &mut self,
        package: &str,
        module_path: &str,
        dependency_key_segments: usize,
        program: &crate::ast::Program,
    ) {
        self.imports.entry(module_path.to_owned()).or_default().extend(
            program.declarations.iter().filter_map(|declaration| match declaration {
                // A module of the standard library names its siblings without the `std::`
                // prefix (`import io;`); the declarations of `io` are registered as `std::io`.
                TopLevelDecl::Import(import) => {
                    let mut import = import.clone();
                    import.path =
                        super::super::declarations::qualify_import_path(module_path, &import.path);
                    Some(import)
                }
                _ => None,
            }),
        );
        let source = Arc::new(program.clone());
        for (declaration_index, declaration) in program.declarations.iter().enumerate() {
            // An imported verb is a binding to its source declaration, which
            // its own module registers; it is not a declaration of the
            // importer (ADR-0108).
            if matches!(declaration, TopLevelDecl::ExternalVerb(verb) if verb.module_import) {
                continue;
            }
            let Some((kind, name)) = export_identity(declaration) else { continue };
            let identity = DeclarationIdentity::Declaration(
                DeclarationPath::new(super::RegistryToken::new(), package, module_path, name)
                    .under_dependency_key(dependency_key_segments),
            );
            // A type that carries another identity is the copy of a declaration
            // that its own module registers (ADR-0141); it is no new type.
            let stamped = super::identity::declared_identity(declaration)
                .filter(|stamped| stamped.identity() != &identity);
            if let Some(provider) = stamped {
                // The declaration of its own module is the type; the copy only lets the program
                // name it without a qualifier.
                let name = name_of(&identity);
                if !self.leaves_out(module_path, provider, &name) {
                    self.copies.insert((module_path.to_owned(), name), provider.identity().clone());
                }
                continue;
            }
            self.insert_registered(identity, kind, source.clone(), declaration_index);
        }
    }

    #[cfg(test)]
    pub(crate) fn register_declaration(
        &mut self,
        package: &str,
        module_path: &str,
        declaration: &TopLevelDecl,
    ) {
        if let Some((kind, name)) = export_identity(declaration).or_else(|| {
            let (kind, name) = match declaration {
                TopLevelDecl::Struct(value) => ("struct", &value.name),
                TopLevelDecl::Enum(value) => ("enum", &value.name),
                TopLevelDecl::Pack(value) => ("pack", &value.name),
                TopLevelDecl::Role(value) => ("role", &value.name),
                TopLevelDecl::Verb(value) => ("verb", &value.name),
                TopLevelDecl::ExternalVerb(value) => ("external", &value.name),
                TopLevelDecl::Constant(value) => ("constant", &value.name),
                TopLevelDecl::Serialize(value) => ("serialize", &value.name),
                TopLevelDecl::Perform(_)
                | TopLevelDecl::Import(_)
                | TopLevelDecl::OpenSibling(_) => return None,
            };
            Some((kind, name.clone()))
        }) {
            let identity = DeclarationIdentity::Declaration(DeclarationPath::new(
                super::RegistryToken::new(),
                package,
                module_path,
                name,
            ));
            let source = Arc::new(Program {
                file_metadata: Vec::new(),
                declarations: vec![declaration.clone()],
            });
            self.insert_registered(identity, kind, source, 0);
        }
    }

    fn insert_registered(
        &mut self,
        identity: DeclarationIdentity,
        kind: &str,
        source: Arc<Program>,
        declaration_index: usize,
    ) {
        let key = identity.key();
        if self.declarations.contains_key(&key) {
            return;
        }
        let DeclarationIdentity::Declaration(path) = &identity else { return };
        if kind == "enum" {
            self.enum_names.insert(path.name().to_owned());
        }
        if matches!(kind, "struct" | "enum" | "pack" | "role") {
            self.type_homes.entry(path.name().to_owned()).or_default().insert(key.clone());
        }
        self.index
            .entry((path.module_path().to_owned(), path.name().to_owned()))
            .or_default()
            .push(identity.clone());
        self.declarations.insert(
            key,
            RegisteredDeclaration { identity, kind: kind.to_owned(), source, declaration_index },
        );
    }
}

fn unit_declaration_key(plan: &ModuleCompilationPlan, unit: &ModuleUnit) -> String {
    let closure = plan
        .units()
        .iter()
        .map(|dependency| dependency.identity().source_key())
        .collect::<Vec<_>>()
        .join("|");
    format!(
        "{}::{}@{}#{}",
        unit.identity().package(),
        unit.identity().module_path(),
        unit.identity().source_key(),
        closure
    )
}

fn is_const_literal(value: &str) -> bool {
    value.chars().next().is_some_and(|character| character.is_ascii_digit())
}

fn name_of(identity: &DeclarationIdentity) -> String {
    match identity {
        DeclarationIdentity::Declaration(path) => path.name().to_owned(),
        other => other.key(),
    }
}
