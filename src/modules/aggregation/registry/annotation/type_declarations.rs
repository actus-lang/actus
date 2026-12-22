//! Annotation of the type declarations of a module (ADR-0108, REQ-TYPE-0025):
//! structs, enums, packs, roles, serialization contracts and `perform`s, and
//! the generic parameters and variant patterns that name types.

use crate::ast::{GenericParam, GenericParamKind};

use super::callables::{Scope, annotate_callable};
use crate::modules::aggregation::registry::DeclarationRegistry;

impl DeclarationRegistry {
    /// REQ-TYPE-0025: stamps the identity of a struct and resolves its fields.
    pub(super) fn annotate_struct(&self, scope: Scope<'_>, value: &mut crate::ast::StructDef) {
        let scope = self.declaring_scope(scope, value.identity);
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        self.annotate_generics(scope, &mut value.generic_parameters);
        let owner = self.type_owner(scope, value.identity, &value.name, &value.generic_parameters);
        let scope = scope.generic(&owner, &value.generic_parameters);
        for field in &mut value.fields {
            self.resolve_scoped_type_name(scope, &mut field.ty);
        }
        self.spell_declaration(value.identity, &mut value.name);
    }

    /// REQ-TYPE-0025: stamps the identity of an enum and resolves its payloads.
    pub(super) fn annotate_enum_declaration(
        &self,
        scope: Scope<'_>,
        value: &mut crate::ast::EnumDef,
    ) {
        let scope = self.declaring_scope(scope, value.identity);
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        self.annotate_generics(scope, &mut value.generic_parameters);
        let owner = self.type_owner(scope, value.identity, &value.name, &value.generic_parameters);
        self.annotate_enum(scope.generic(&owner, &value.generic_parameters), &mut value.variants);
        self.spell_declaration(value.identity, &mut value.name);
    }

    pub(super) fn annotate_serialize(
        &self,
        scope: Scope<'_>,
        value: &mut crate::ast::SerializeDecl,
    ) {
        self.resolve_scoped_type_name(scope, &mut value.source_type);
        for section in &mut value.sections {
            if let crate::ast::SerializeSection::Version { ty, .. } = section {
                self.resolve_scoped_type_name(scope, ty);
            }
        }
    }

    /// REQ-TYPE-0025: the roles a generic parameter is bound by and the type of
    /// a constant parameter resolve in the scope that declares the parameters.
    pub(super) fn annotate_generics(&self, scope: Scope<'_>, generics: &mut [GenericParam]) {
        for parameter in generics {
            for bound in parameter.bound.iter_mut().chain(&mut parameter.bounds) {
                self.resolve_scoped_type_name(scope, bound);
            }
            if let GenericParamKind::Const { domain } = &mut parameter.kind {
                self.resolve_scoped_type_name(scope, domain);
            }
        }
    }

    pub(super) fn annotate_enum(&self, scope: Scope<'_>, variants: &mut [crate::ast::EnumVariant]) {
        for variant in variants {
            match &mut variant.payload {
                crate::ast::EnumPayload::Tuple(fields) => {
                    for field in fields {
                        self.resolve_scoped_type_name(scope, field);
                    }
                }
                crate::ast::EnumPayload::Struct(fields) => {
                    for field in fields {
                        self.resolve_scoped_type_name(scope, &mut field.ty);
                    }
                }
                crate::ast::EnumPayload::Unit => {}
            }
        }
    }

    pub(super) fn annotate_pack(&self, scope: Scope<'_>, value: &mut crate::ast::PackDecl) {
        let scope = self.declaring_scope(scope, value.identity);
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        for field in &mut value.fields {
            self.resolve_scoped_type_name(scope, &mut field.ty);
            self.fold_pack_offset(scope, field);
            if let Some(default_value) = &mut field.default_value {
                self.annotate_expr(scope, default_value);
            }
        }
        match &mut value.storage {
            crate::ast::PackStorage::Scalar(value) => self.resolve_scoped_type_name(scope, value),
            crate::ast::PackStorage::ByteArray { type_name, element, .. } => {
                self.resolve_scoped_type_name(scope, type_name);
                self.resolve_scoped_type_name(scope, element);
            }
        }
        self.spell_declaration(value.identity, &mut value.name);
    }

    /// REQ-TYPE-0025: resolves the role a `perform` names; `Drop` is the
    /// compiler's own role and has no declaration.
    pub(super) fn annotate_perform(&self, scope: Scope<'_>, value: &mut crate::ast::PerformDecl) {
        let scope = self.performing_scope(scope, value.provider_module.as_deref());
        self.resolve_scoped_type_name(scope, &mut value.target);
        if value.role_type.is_none() && value.role_name != "Drop" {
            let mut role = crate::ast::TypeName::unresolved(
                value.role_name.clone(),
                Vec::new(),
                None,
                value.span,
            );
            self.resolve_scoped_type_name(scope, &mut role);
            value.role_type = Some(role);
        }
        for verb in &mut value.methods {
            self.annotate_generics(scope, &mut verb.generic_parameters);
            let owner = if verb.generic_parameters.is_empty() {
                String::new()
            } else {
                format!("{}::{}::{}", value.target.canonical_key(), value.role_name, verb.name)
            };
            let scope = scope.generic(&owner, &verb.generic_parameters);
            annotate_callable(self, scope, &mut verb.params, &mut verb.return_type);
            self.annotate_block(scope, &mut verb.body);
        }
        if let Some(role) = value.role_type.as_ref().filter(|role| self.is_declared_type(role)) {
            value.role_name = role.name.clone();
        }
    }

    /// REQ-TYPE-0025: stamps the identity of a role and resolves its methods.
    pub(super) fn annotate_role(&self, scope: Scope<'_>, value: &mut crate::ast::RoleDecl) {
        let scope = self.declaring_scope(scope, value.identity);
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        for method in &mut value.methods {
            annotate_callable(self, scope, &mut method.params, &mut method.return_type);
        }
        self.spell_declaration(value.identity, &mut value.name);
    }

    /// REQ-TYPE-0025: the enum a variant pattern names.
    pub(super) fn annotate_pattern(&self, scope: Scope<'_>, pattern: &mut crate::ast::Pattern) {
        let crate::ast::Pattern::Variant { enum_name, enum_type, span, .. } = pattern else {
            return;
        };
        if enum_type.is_none() {
            let mut type_name =
                crate::ast::TypeName::unresolved(enum_name.clone(), Vec::new(), None, *span);
            self.resolve_scoped_type_name(scope, &mut type_name);
            *enum_type = Some(type_name);
        }
        if let Some(type_name) = enum_type.as_ref().filter(|ty| self.is_declared_type(ty)) {
            *enum_name = type_name.name.clone();
        }
    }

    /// REQ-TYPE-0025: a type that a program holds as a copy of the declaration of another module
    /// names its field and payload types the way that module does, so the copy and the
    /// declaration have the same field types whatever else the program declares.
    pub(super) fn declaring_scope<'a>(
        &self,
        scope: Scope<'a>,
        identity: Option<crate::ast::DeclarationId>,
    ) -> Scope<'a> {
        let Some(crate::ast::DeclarationIdentity::Declaration(path)) =
            identity.map(|identity| identity.identity())
        else {
            return scope;
        };
        let module = path.module_path();
        let declared_there = self.imports.contains_key(module)
            || self.index.keys().any(|(declaring, _)| declaring == module);
        if module == scope.module_path || !declared_there {
            return scope;
        }
        Scope { module_path: module, ..scope }
    }

    /// REQ-MOD-0013: a copy of the `perform` of another module names its role and its target
    /// the way that module does.
    fn performing_scope<'a>(&'a self, scope: Scope<'a>, provider: Option<&'a str>) -> Scope<'a> {
        let Some(module) = provider else { return scope };
        let declared_there = self.imports.contains_key(module)
            || self.index.keys().any(|(declaring, _)| declaring == module);
        if module == scope.module_path || !declared_there {
            return scope;
        }
        Scope { module_path: module, ..scope }
    }

    /// REQ-TYPE-0026: a declaration is named by the spelling of its identity.
    fn spell_declaration(&self, identity: Option<crate::ast::DeclarationId>, name: &mut String) {
        if let Some(spelling) = identity.and_then(|identity| self.type_spelling(identity)) {
            *name = spelling;
        }
    }

    /// Whether `type_name` names a declared struct, enum, pack or role.
    pub(super) fn is_declared_type(&self, type_name: &crate::ast::TypeName) -> bool {
        type_name.resolved.and_then(|identity| self.type_spelling(identity)).is_some()
    }

    /// The key of the generic declaration that owns the parameters of a type
    /// declaration: found by the name the module declares, or by the identity
    /// of a declaration that was already spelled.
    fn type_owner(
        &self,
        scope: Scope<'_>,
        identity: Option<crate::ast::DeclarationId>,
        name: &str,
        parameters: &[GenericParam],
    ) -> String {
        let indexed = self.index.contains_key(&(scope.module_path.to_owned(), name.to_owned()));
        match identity {
            Some(identity) if !parameters.is_empty() && !indexed => identity.key(),
            _ => self.generic_owner(scope, name, parameters),
        }
    }
}

/// REQ-TYPE-0026: one spelling per type identity.
#[cfg(test)]
mod tests {
    use crate::ast::{Program, TopLevelDecl};
    use crate::modules::aggregation::registry::{
        DeclarationRegistry, ROOT_MODULE_PATH, provider_declaration_id,
    };
    use crate::semantic::SemanticErrorKind;
    use crate::session::{CompilationSession, parse_source};

    /// Parses `source` through a compilation session, as the plan does.
    fn parsed(source: &str) -> Program {
        let session = CompilationSession::new();
        parse_source(Some(&session), std::path::Path::new("fixture.act"), source)
            .program()
            .expect("fixture parses")
    }

    /// A registry that holds `modules` (module path, source) of package `app` and
    /// the program `main`, each annotated in its own module.
    fn registry_with(modules: &[(&str, &str)], main: &str) -> (DeclarationRegistry, Vec<Program>) {
        let mut registry = DeclarationRegistry::default();
        let mut programs = modules.iter().map(|(_, source)| parsed(source)).collect::<Vec<_>>();
        programs.push(parsed(main));
        for ((path, _), program) in modules.iter().zip(&programs) {
            registry.register_program("app", path, program);
        }
        registry.register_program("app", ROOT_MODULE_PATH, programs.last().expect("main"));
        let paths = modules.iter().map(|(path, _)| *path).chain([ROOT_MODULE_PATH]);
        for (path, program) in paths.zip(&mut programs) {
            registry.annotate_program_headers(path, program);
        }
        (registry, programs)
    }

    fn struct_named(program: &Program, index: usize) -> &crate::ast::StructDef {
        program
            .declarations
            .iter()
            .filter_map(|declaration| match declaration {
                TopLevelDecl::Struct(value) => Some(value),
                _ => None,
            })
            .nth(index)
            .expect("struct")
    }

    const HEADER: &str = "open struct Header { length: Int, } open struct Other { n: Int, }";
    const MAIN: &str = "import left; import right; \
        struct Own { first: left::Header, second: right::Header, third: left::Other, }";

    /// REQ-TYPE-0026
    #[test]
    fn two_types_of_one_name_are_spelled_by_their_module_and_a_unique_one_by_its_name() {
        let other = "open struct Header { length: Int, flags: Int, }";
        let (_, programs) = registry_with(&[("left", HEADER), ("right", other)], MAIN);
        let own = struct_named(&programs[2], 0);
        assert_eq!(own.fields[0].ty.name, "left::Header");
        assert_eq!(own.fields[1].ty.name, "right::Header");
        assert_eq!(own.fields[2].ty.name, "Other");
        assert_eq!(struct_named(&programs[0], 0).name, "left::Header");
        assert_eq!(struct_named(&programs[1], 0).name, "right::Header");
        assert_eq!(struct_named(&programs[0], 1).name, "Other");
        assert_ne!(own.fields[0].ty.resolved, own.fields[1].ty.resolved);
    }

    /// REQ-TYPE-0026
    #[test]
    fn every_spelling_of_one_declaration_gives_one_spelling() {
        let main = "import left; import { left as alias }; import { open left }; \
            struct Own { a: left::Header, b: alias::Header, c: Header, }";
        let (_, programs) = registry_with(&[("left", HEADER)], main);
        let own = struct_named(&programs[1], 0);
        assert!(own.fields.iter().all(|field| field.ty.name == "Header"), "{own:?}");
    }

    /// REQ-TYPE-0026
    #[test]
    fn the_programs_own_type_keeps_its_bare_name_beside_an_imported_one() {
        let main = "import left; struct Header { n: Int, } \
            struct Own { mine: Header, theirs: left::Header, }";
        let (_, programs) = registry_with(&[("left", HEADER)], main);
        let own = struct_named(&programs[1], 1);
        assert_eq!(own.fields[0].ty.name, "Header");
        assert_eq!(own.fields[1].ty.name, "left::Header");
        assert_eq!(struct_named(&programs[1], 0).name, "Header");
    }

    /// REQ-TYPE-0026
    #[test]
    fn a_literal_a_pattern_and_a_perform_name_the_spelling_of_their_type() {
        let provider = |role: &str| {
            format!(
                "open struct Header {{ length: Int, }} open enum Kind {{ A, B, }} \
                 open role {role} {{ verb speak(abs self: Self) -> Int; }}"
            )
        };
        let main = "import left; import { right as r }; \
            verb read(abs kind: r::Kind) -> Int { return case kind { r::Kind.A => 0, r::Kind.B => 1, }; } \
            verb build() -> Int { erg header: r::Header = r::Header { length: 1 }; return 0; }";
        let right = provider("Speaker");
        let (_, programs) =
            registry_with(&[("left", &provider("Speaker")), ("right", &right)], main);
        let TopLevelDecl::Verb(read) = &programs[2].declarations[2] else { panic!("read") };
        let crate::ast::Stmt::Return { value: crate::ast::Expr::Case { branches, .. }, .. } =
            &read.body.statements[0]
        else {
            panic!("a case")
        };
        let crate::ast::Pattern::Variant { enum_name, enum_type, .. } = &branches[0].pattern else {
            panic!("a variant pattern")
        };
        assert_eq!(enum_name, "right::Kind");
        assert_eq!(enum_type.as_ref().map(|ty| ty.name.as_str()), Some("right::Kind"));
        let TopLevelDecl::Verb(build) = &programs[2].declarations[3] else { panic!("build") };
        let crate::ast::Stmt::OwnerDecl { ty, initializer, .. } = &build.body.statements[0] else {
            panic!("owner")
        };
        assert_eq!(ty.as_deref(), Some("right::Header"));
        assert!(
            matches!(initializer, crate::ast::Expr::StructLit { name, .. } if name == "right::Header")
        );
    }

    /// REQ-TYPE-0026
    #[test]
    fn a_perform_names_its_role_by_the_spelling_of_the_role() {
        let role = "open role Speaker { verb speak(abs self: Self) -> Int; }";
        let main = "import left; import { right as r }; struct Own { n: Int, } \
            perform r::Speaker for Own { verb speak(abs self: Own) -> Int { return 1; } }";
        let (_, programs) = registry_with(&[("left", role), ("right", role)], main);
        let performs = programs[2]
            .declarations
            .iter()
            .filter_map(|declaration| match declaration {
                TopLevelDecl::Perform(value) => Some(value),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(performs[0].role_name, "right::Speaker");
    }

    /// REQ-TYPE-0026
    #[test]
    fn a_copy_of_an_imported_declaration_is_not_a_second_type() {
        let mut registry = DeclarationRegistry::default();
        let left = parsed(HEADER);
        registry.register_program("app", "left", &left);
        let mut main = parsed("import left; struct Own { a: left::Header, }");
        let mut copy = left.declarations[0].clone();
        if let TopLevelDecl::Struct(value) = &mut copy {
            value.identity = Some(provider_declaration_id("app", "left", 0, "Header"));
        }
        main.declarations.push(copy);
        registry.register_program("app", ROOT_MODULE_PATH, &main);
        registry.annotate_program_headers(ROOT_MODULE_PATH, &mut main);
        assert_eq!(struct_named(&main, 0).fields[0].ty.name, "Header");
    }

    const LEFT_HEADER: &str = "open struct Header { length: Int, } \
        open enum Kind { A, B(Int), } \
        open verb make() -> Header { return Header { length: 1 }; }";
    const RIGHT_HEADER: &str = "open struct Header { length: Int, flags: Int, } \
        open enum Kind { A, B(Int), C, } \
        open verb make() -> Header { return Header { length: 2, flags: 3 }; }";

    /// The program of `left`, `right` and a `main` that uses both, as one program, the way the
    /// analysis sees an aggregated plan, and the result of analyzing it.
    fn analyzed(main_body: &str) -> Result<(), crate::semantic::SemanticError> {
        let main = format!(
            "import left; import right; \
             verb take(abs header: left::Header) -> Int {{ return header.length; }} \
             verb main() -> Int {{ {main_body} }}"
        );
        let (_, programs) = registry_with(&[("left", LEFT_HEADER), ("right", RIGHT_HEADER)], &main);
        let declarations = programs
            .into_iter()
            .flat_map(|program| program.declarations)
            .filter(|declaration| !matches!(declaration, TopLevelDecl::Verb(verb) if verb.name == "make"))
            .collect();
        crate::semantic::analyze_resolved(&Program { file_metadata: Vec::new(), declarations })
            .map(|_| ())
    }

    /// REQ-TYPE-0026
    #[test]
    fn two_types_of_one_spelled_name_are_used_each_by_its_own_fields() {
        let result = analyzed(
            "erg a: left::Header = left::Header { length: 1 }; \
             erg b: right::Header = right::Header { length: 2, flags: 3 }; \
             return take(header: abs a) + b.flags + a.length;",
        );
        assert!(result.is_ok(), "{:?}", result.err().map(|error| error.kind));
    }

    /// REQ-TYPE-0026
    #[test]
    fn a_value_of_one_spelled_type_is_not_a_value_of_the_other() {
        let binding = analyzed(
            "erg a: left::Header = left::Header { length: 1 }; \
             erg b: right::Header = a; return b.flags;",
        );
        assert!(
            matches!(
                binding.as_ref().err().map(|error| &error.kind),
                Some(SemanticErrorKind::BindingTypeMismatch { .. })
            ),
            "a left::Header was bound as a right::Header: {:?}",
            binding.err().map(|error| error.kind)
        );
        let argument = analyzed(
            "erg b: right::Header = right::Header { length: 2, flags: 3 }; \
             return take(header: abs b);",
        );
        assert!(
            matches!(
                argument.as_ref().err().map(|error| &error.kind),
                Some(SemanticErrorKind::TypeMismatch { .. })
            ),
            "a right::Header was passed as a left::Header: {:?}",
            argument.err().map(|error| error.kind)
        );
    }

    /// REQ-TYPE-0026
    #[test]
    fn an_enum_of_a_spelled_name_has_its_own_variants() {
        let accepted = analyzed(
            "erg k: right::Kind = right::Kind.C; \
             return case k { right::Kind.A => 0, right::Kind.B(n) => n, right::Kind.C => 2, };",
        );
        assert!(accepted.is_ok(), "{:?}", accepted.err().map(|error| error.kind));
        let rejected = analyzed("erg k: left::Kind = left::Kind.C; return 0;");
        assert!(
            matches!(
                rejected.as_ref().err().map(|error| &error.kind),
                Some(SemanticErrorKind::UnknownEnumVariant { .. })
            ),
            "left::Kind has no variant C: {:?}",
            rejected.err().map(|error| error.kind)
        );
    }

    /// REQ-TYPE-0026
    #[test]
    fn a_generic_instance_of_a_spelled_type_keeps_its_argument() {
        let accepted = analyzed(
            "erg a: left::Header = left::Header { length: 1 }; \
             erg o: Option[left::Header] = Option[left::Header].Some(a); \
             return case o { Option.Some(header) => header.length, Option.None => 0, };",
        );
        assert!(accepted.is_ok(), "{:?}", accepted.err().map(|error| error.kind));
        let rejected = analyzed(
            "erg a: left::Header = left::Header { length: 1 }; \
             erg o: Option[right::Header] = Option[left::Header].Some(a); return 0;",
        );
        assert!(rejected.is_err(), "an Option of left::Header is not an Option of right::Header");
    }
}
