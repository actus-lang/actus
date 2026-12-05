//! Annotation of the type declarations of a module (ADR-0108, REQ-TYPE-0025):
//! structs, enums, packs, roles, serialization contracts and `perform`s, and
//! the generic parameters and variant patterns that name types.

use crate::ast::{GenericParam, GenericParamKind};

use super::DeclarationRegistry;
use super::annotation::{Scope, annotate_callable};

impl DeclarationRegistry {
    /// REQ-TYPE-0025: stamps the identity of a struct and resolves its fields.
    pub(super) fn annotate_struct(&self, scope: Scope<'_>, value: &mut crate::ast::StructDef) {
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        self.annotate_generics(scope, &mut value.generic_parameters);
        let owner = self.generic_owner(scope, &value.name, &value.generic_parameters);
        let scope = scope.generic(&owner, &value.generic_parameters);
        for field in &mut value.fields {
            self.resolve_scoped_type_name(scope, &mut field.ty);
        }
    }

    /// REQ-TYPE-0025: stamps the identity of an enum and resolves its payloads.
    pub(super) fn annotate_enum_declaration(
        &self,
        scope: Scope<'_>,
        value: &mut crate::ast::EnumDef,
    ) {
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        self.annotate_generics(scope, &mut value.generic_parameters);
        let owner = self.generic_owner(scope, &value.name, &value.generic_parameters);
        self.annotate_enum(scope.generic(&owner, &value.generic_parameters), &mut value.variants);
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
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        for field in &mut value.fields {
            self.resolve_scoped_type_name(scope, &mut field.ty);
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
    }

    /// REQ-TYPE-0025: resolves the role a `perform` names; `Drop` is the
    /// compiler's own role and has no declaration.
    pub(super) fn annotate_perform(&self, scope: Scope<'_>, value: &mut crate::ast::PerformDecl) {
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
    }

    /// REQ-TYPE-0025: stamps the identity of a role and resolves its methods.
    pub(super) fn annotate_role(&self, scope: Scope<'_>, value: &mut crate::ast::RoleDecl) {
        value.identity = value.identity.or_else(|| self.type_id(scope, &value.name));
        for method in &mut value.methods {
            annotate_callable(self, scope, &mut method.params, &mut method.return_type);
        }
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
    }
}
