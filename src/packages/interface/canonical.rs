//! The items of the interface, read from exported declarations whose types the
//! plan annotation resolved (ADR-0108): every type that names a declaration is
//! written by its canonical identity, never by the path written to reach it,
//! and a type of a dependency also by the compatibility series of the
//! dependency version the build resolved.

use std::collections::BTreeMap;

use super::model::{
    FieldSignature, InterfaceItem, ItemShape, MethodSignature, ParamSignature, VariantSignature,
    VerbSignature,
};
use crate::ast::{
    DeclarationId, DeclarationIdentity, DeclarationPath, EnumPayload, GenericParam,
    GenericParamKind, MetaAttribute, PackField, Param, ReturnAccess, ReturnType, Role, RoleId,
    StructField, StructFieldRole, TopLevelDecl, TypeName,
};

/// Why a declaration has no canonical form: a type it names did not resolve,
/// or names a package of no known version.
pub(super) type Unresolved = String;

fn unresolved(name: impl std::fmt::Display) -> Unresolved {
    format!("the type `{name}` resolves to no declaration")
}

/// How the types of one build are named: the identity namespace of the
/// package being read, and the compatibility series of each dependency
/// package by its canonical package.
pub(super) struct TypeNames<'a> {
    pub(super) package: &'a str,
    pub(super) series: &'a BTreeMap<String, String>,
}

/// The generic parameters, the parameters and the return type of a verb.
type SignatureParts<'a> = (&'a [GenericParam], &'a [Param], Option<&'a ReturnType>);

impl TypeNames<'_> {
    /// The item of an exported declaration of `module`, or `None` for an
    /// import or an opening, which declare nothing.
    ///
    /// REQ-PKG-0047, REQ-PKG-0048
    pub(super) fn item_of(
        &self,
        module: &str,
        declaration: &TopLevelDecl,
    ) -> Result<Option<InterfaceItem>, Unresolved> {
        let (name, shape) = match declaration {
            TopLevelDecl::Constant(constant) => {
                (constant.name.clone(), ItemShape::Constant { ty: self.type_text(&constant.ty)? })
            }
            TopLevelDecl::Verb(verb) => {
                let parts =
                    (&verb.generic_parameters[..], &verb.params[..], verb.return_type.as_ref());
                (verb.name.clone(), ItemShape::Verb(self.signature(parts, &verb.metadata, false)?))
            }
            TopLevelDecl::ExternalVerb(verb) => {
                // An intrinsic is an action, like a verb with a body.
                let native = verb.intrinsic().is_none();
                let parts =
                    (&verb.generic_parameters[..], &verb.params[..], verb.return_type.as_ref());
                (verb.name.clone(), ItemShape::Verb(self.signature(parts, &verb.metadata, native)?))
            }
            TopLevelDecl::Struct(definition) => (
                declared_name(definition.identity, &definition.name),
                ItemShape::Struct {
                    generics: self.generics_text(&definition.generic_parameters)?,
                    fields: self.all(&definition.fields, |field| self.struct_field(field))?,
                },
            ),
            TopLevelDecl::Pack(pack) => (
                declared_name(pack.identity, &pack.name),
                ItemShape::Pack { fields: self.all(&pack.fields, |field| self.pack_field(field))? },
            ),
            TopLevelDecl::Enum(definition) => (
                declared_name(definition.identity, &definition.name),
                ItemShape::Enum {
                    generics: self.generics_text(&definition.generic_parameters)?,
                    variants: self.all(&definition.variants, |variant| self.variant(variant))?,
                },
            ),
            TopLevelDecl::Role(role) => {
                (declared_name(role.identity, &role.name), self.role_shape(role)?)
            }
            TopLevelDecl::Perform(perform) => self.perform_item(perform)?,
            TopLevelDecl::Serialize(serialize) => (
                serialize.name.clone(),
                ItemShape::Serialize { source: self.type_text(&serialize.source_type)? },
            ),
            TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_) => return Ok(None),
        };
        Ok(Some(InterfaceItem { module: module.to_owned(), name, shape }))
    }

    /// Each of `parts` written by `write`, or the first failure.
    fn all<T, U>(
        &self,
        parts: &[T],
        write: impl Fn(&T) -> Result<U, Unresolved>,
    ) -> Result<Vec<U>, Unresolved> {
        parts.iter().map(write).collect()
    }

    /// `perform <role> for <target>`: the role and the target by their
    /// identities. `Drop`, the compiler's own role, has no declaration and
    /// keeps its name.
    fn perform_item(
        &self,
        perform: &crate::ast::PerformDecl,
    ) -> Result<(String, ItemShape), Unresolved> {
        let role = match perform.role.map(RoleId::declaration) {
            Some(Some(role)) => self.canonical_name(role)?,
            Some(None) => perform.role_name.clone(),
            None => return Err(unresolved(&perform.role_name)),
        };
        let methods = self.all(&perform.methods, |method| self.perform_method(method))?;
        let name = format!("{role} for {}", self.type_text(&perform.target)?);
        Ok((name, ItemShape::Perform { methods }))
    }

    fn role_shape(&self, role: &crate::ast::RoleDecl) -> Result<ItemShape, Unresolved> {
        let methods = self.all(&role.methods, |method| {
            let parts = (&[][..], &method.params[..], method.return_type.as_ref());
            Ok(MethodSignature {
                name: method.name.clone(),
                signature: self.signature(parts, &method.metadata, false)?,
            })
        })?;
        Ok(ItemShape::Role { methods })
    }

    fn perform_method(&self, method: &crate::ast::VerbDecl) -> Result<MethodSignature, Unresolved> {
        let parts = (&[][..], &method.params[..], method.return_type.as_ref());
        Ok(MethodSignature {
            name: method.name.clone(),
            signature: self.signature(parts, &method.metadata, false)?,
        })
    }

    fn signature(
        &self,
        (generics, params, returns): SignatureParts<'_>,
        metadata: &[MetaAttribute],
        external: bool,
    ) -> Result<VerbSignature, Unresolved> {
        let params = self.all(params, |param| {
            Ok(ParamSignature {
                role: role_text(&param.role).to_owned(),
                name: param.name.clone(),
                ty: self.type_text(&param.ty)?,
            })
        })?;
        let returns = returns
            .map(|returned| {
                self.type_text(&returned.ty).map(|ty| match returned.access {
                    ReturnAccess::Owned => ty,
                    ReturnAccess::Abs => format!("abs {ty}"),
                })
            })
            .transpose()?;
        let effects = super::extract::declared_effects(metadata);
        let generics = self.generics_text(generics)?;
        Ok(VerbSignature { generics, params, returns, effects, external })
    }

    /// A type by its canonical identity, with the role of a reference in front
    /// when it has one: `abs builtin::Buffer`.
    ///
    /// REQ-PKG-0048
    pub(super) fn type_text(&self, ty: &TypeName) -> Result<String, Unresolved> {
        let canonical = self.canonical_type(ty)?;
        Ok(match &ty.reference_role {
            Some(role) => format!("{} {canonical}", role_text(role)),
            None => canonical,
        })
    }

    /// `builtin::Result[builtin::Int, app::Error]`: the identity of the type
    /// and of each type argument, in order. A generic parameter is written by
    /// its declared name and a constant argument by its value. A type without
    /// an identity has no canonical form, and the interface is not read.
    /// REQ-CG-0049: a name that no declaration has gives a type no identity,
    /// and neither does a builtin of a name that the language declares no
    /// type for.
    ///
    /// REQ-PKG-0048
    fn canonical_type(&self, ty: &TypeName) -> Result<String, Unresolved> {
        let declared = ty.resolved.filter(|identity| identity.identity().names_a_declaration());
        // `Self` in a role declaration is the receiver of whatever type performs the role
        // (ADR-0014); it names no declaration and is written as it is.
        if ty.name == "Self" && ty.arguments.is_empty() && declared.is_none() {
            return Ok("Self".to_owned());
        }
        let name = self.canonical_name(declared.ok_or_else(|| unresolved(ty))?)?;
        if ty.arguments.is_empty() {
            return Ok(name);
        }
        let arguments = self.all(&ty.arguments, |argument| self.type_text(argument))?;
        Ok(format!("{name}[{}]", arguments.join(", ")))
    }

    /// What `declaration` is named by its identity.
    fn canonical_name(&self, declaration: DeclarationId) -> Result<String, Unresolved> {
        Ok(match declaration.identity() {
            DeclarationIdentity::Declaration(path) => self.declaration_path_text(path)?,
            DeclarationIdentity::Builtin { name } => format!("builtin::{name}"),
            DeclarationIdentity::GenericParameter { name, .. } => name.clone(),
            DeclarationIdentity::Const { value } => value.clone(),
            DeclarationIdentity::Unknown { spelling } => return Err(unresolved(spelling)),
        })
    }

    /// The package, the module of the package that the plan registers the
    /// declaration under (the module whose facade exports it) and the name.
    /// The key a build gave a dependency is no part of it (REQ-PKG-0070), and
    /// a module of the standard library is written below `std` once. A
    /// package other than `std` and the package being read is a dependency,
    /// written with the compatibility series of its resolved version
    /// (`work/codec@1::Header`); a dependency of no known version is an error.
    ///
    /// REQ-PKG-0048, REQ-PKG-0086
    fn declaration_path_text(&self, path: &DeclarationPath) -> Result<String, Unresolved> {
        let name = path.symbol_name();
        let package = path.package();
        if package == "std" {
            return Ok(name
                .strip_prefix("std::std::")
                .map_or(name.clone(), |rest| format!("std::{rest}")));
        }
        if package == self.package {
            return Ok(name);
        }
        let series = self.series.get(package).ok_or_else(|| {
            format!("the type `{name}` is of the package `{package}`, whose version is not known")
        })?;
        let inside = name.strip_prefix(package).unwrap_or(&name);
        Ok(format!("{package}@{series}{inside}"))
    }

    fn generics_text(&self, generics: &[GenericParam]) -> Result<String, Unresolved> {
        if generics.is_empty() {
            return Ok(String::new());
        }
        let parts = self.all(generics, |parameter| {
            let name = match &parameter.kind {
                GenericParamKind::Type => parameter.name.clone(),
                GenericParamKind::Const { domain } => {
                    format!("const {}: {}", parameter.name, self.type_text(domain)?)
                }
            };
            let bounds = parameter
                .bound
                .iter()
                .chain(&parameter.bounds)
                .map(|bound| self.type_text(bound))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(if bounds.is_empty() { name } else { format!("{name}: {}", bounds.join(" + ")) })
        })?;
        Ok(format!("[{}]", parts.join(", ")))
    }

    fn struct_field(&self, field: &StructField) -> Result<FieldSignature, Unresolved> {
        let role = match field.role {
            StructFieldRole::Value => "value",
            StructFieldRole::Erg => "erg",
            StructFieldRole::Abs => "abs",
            StructFieldRole::Ins => "ins",
        };
        let ty = self.type_text(&field.ty)?;
        Ok(FieldSignature { role: role.to_owned(), name: field.name.clone(), ty })
    }

    fn pack_field(&self, field: &PackField) -> Result<FieldSignature, Unresolved> {
        Ok(FieldSignature {
            role: role_text(&field.role).to_owned(),
            name: field.name.clone(),
            ty: format!("{} @{}", self.type_text(&field.ty)?, field.offset),
        })
    }

    fn variant(&self, variant: &crate::ast::EnumVariant) -> Result<VariantSignature, Unresolved> {
        let payload = match &variant.payload {
            EnumPayload::Unit => String::new(),
            EnumPayload::Tuple(types) => {
                format!("({})", self.all(types, |ty| self.type_text(ty))?.join(", "))
            }
            EnumPayload::Struct(fields) => {
                let fields = self.all(fields, |field| {
                    Ok(format!("{}: {}", field.name, self.type_text(&field.ty)?))
                })?;
                format!(" {{ {} }}", fields.join(", "))
            }
        };
        Ok(VariantSignature { name: variant.name.clone(), payload })
    }
}

/// The name a type declaration was declared with. The annotation may respell
/// the name of a type that another module of the build also declares; the
/// identity keeps the declared one.
fn declared_name(identity: Option<crate::ast::DeclarationId>, spelled: &str) -> String {
    identity
        .and_then(crate::ast::DeclarationId::declaration_parts)
        .map_or_else(|| spelled.to_owned(), |(_, _, name)| name.to_owned())
}

fn role_text(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}
