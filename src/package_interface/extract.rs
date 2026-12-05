use std::collections::HashMap;
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::Path;

use super::model::{
    FieldSignature, InterfaceItem, ItemShape, MethodSignature, PackageInterface, ParamSignature,
    VariantSignature, VerbSignature,
};
use crate::ast::{
    EnumPayload, GenericParam, GenericParamKind, MetaAttribute, PackField, Param, ReturnAccess,
    ReturnType, Role, StructField, StructFieldRole, TopLevelDecl, TypeName,
};
use crate::modules::{ModuleResolver, exported_declarations};

/// Why the interface of a package could not be read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InterfaceError {
    pub module: String,
    pub message: String,
}

impl Display for InterfaceError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "module `{}`: {}", self.module, self.message)
    }
}

impl std::error::Error for InterfaceError {}

/// The public interface of the package whose sources are under `source_root`:
/// every declaration its modules export, with its full signature. A module is
/// a directory with its facade, or a source file at the root other than the
/// package roots `main.act` and `lib.act`, which hold no declarations of their
/// own (the `open` lines of `lib.act` only name modules; ADR-0140).
///
/// REQ-PKG-0047, REQ-PKG-0064
pub fn package_interface(source_root: &Path) -> Result<PackageInterface, InterfaceError> {
    let resolver = ModuleResolver::new(source_root);
    let mut items = Vec::new();
    for module in module_names(source_root) {
        let exported =
            exported_declarations(&resolver, &module, &HashMap::new()).map_err(|error| {
                InterfaceError { module: module.clone(), message: error.to_string() }
            })?;
        for exported in exported {
            items.extend(item_of(&module, &exported.declaration));
        }
    }
    Ok(PackageInterface::from_items(items))
}

fn module_names(source_root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(source_root) else { return Vec::new() };
    let mut names = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_stem()?.to_str()?.to_owned();
            let is_module = if path.is_dir() {
                path.join(format!("{name}.act")).is_file()
            } else {
                path.extension().is_some_and(|extension| extension == "act")
                    && name != "main"
                    && name != "lib"
            };
            is_module.then_some(name)
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn item_of(module: &str, declaration: &TopLevelDecl) -> Option<InterfaceItem> {
    let (name, shape) = match declaration {
        TopLevelDecl::Constant(constant) => {
            (constant.name.clone(), ItemShape::Constant { ty: type_text(&constant.ty) })
        }
        TopLevelDecl::Verb(verb) => {
            let shape = signature(
                &verb.generic_parameters,
                &verb.params,
                verb.return_type.as_ref(),
                &verb.metadata,
                false,
            );
            (verb.name.clone(), ItemShape::Verb(shape))
        }
        TopLevelDecl::ExternalVerb(verb) => {
            let shape = signature(
                &verb.generic_parameters,
                &verb.params,
                verb.return_type.as_ref(),
                &verb.metadata,
                true,
            );
            (verb.name.clone(), ItemShape::Verb(shape))
        }
        TopLevelDecl::Struct(definition) => (
            definition.name.clone(),
            ItemShape::Struct {
                generics: generics_text(&definition.generic_parameters),
                fields: definition.fields.iter().map(struct_field).collect(),
            },
        ),
        TopLevelDecl::Pack(pack) => (
            pack.name.clone(),
            ItemShape::Pack { fields: pack.fields.iter().map(pack_field).collect() },
        ),
        TopLevelDecl::Enum(definition) => (
            definition.name.clone(),
            ItemShape::Enum {
                generics: generics_text(&definition.generic_parameters),
                variants: definition.variants.iter().map(variant).collect(),
            },
        ),
        TopLevelDecl::Role(role) => (role.name.clone(), role_shape(role)),
        TopLevelDecl::Perform(perform) => (
            format!("{} for {}", perform.role_name, type_text(&perform.target)),
            ItemShape::Perform { methods: perform.methods.iter().map(perform_method).collect() },
        ),
        TopLevelDecl::Serialize(serialize) => (
            serialize.name.clone(),
            ItemShape::Serialize { source: type_text(&serialize.source_type) },
        ),
        TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_) => return None,
    };
    Some(InterfaceItem { module: module.to_owned(), name, shape })
}

fn role_shape(role: &crate::ast::RoleDecl) -> ItemShape {
    let methods = role
        .methods
        .iter()
        .map(|method| MethodSignature {
            name: method.name.clone(),
            signature: signature(
                &[],
                &method.params,
                method.return_type.as_ref(),
                &method.metadata,
                false,
            ),
        })
        .collect();
    ItemShape::Role { methods }
}

fn perform_method(method: &crate::ast::VerbDecl) -> MethodSignature {
    MethodSignature {
        name: method.name.clone(),
        signature: signature(
            &method.generic_parameters,
            &method.params,
            method.return_type.as_ref(),
            &method.metadata,
            false,
        ),
    }
}

fn signature(
    generics: &[GenericParam],
    params: &[Param],
    returns: Option<&ReturnType>,
    metadata: &[MetaAttribute],
    external: bool,
) -> VerbSignature {
    let mut effects = metadata
        .iter()
        .filter_map(|attribute| match attribute {
            MetaAttribute::Effect(effect) => Some(effect.name().to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    effects.sort();
    effects.dedup();
    VerbSignature {
        generics: generics_text(generics),
        params: params
            .iter()
            .map(|param| ParamSignature {
                role: role_text(&param.role).to_owned(),
                name: param.name.clone(),
                ty: type_text(&param.ty),
            })
            .collect(),
        returns: returns.map(|returned| match returned.access {
            ReturnAccess::Owned => type_text(&returned.ty),
            ReturnAccess::Abs => format!("abs {}", type_text(&returned.ty)),
        }),
        effects,
        external,
    }
}

fn role_text(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}

/// A type as written, with the role of a reference in front when it has one.
fn type_text(ty: &TypeName) -> String {
    match &ty.reference_role {
        Some(role) => format!("{} {ty}", role_text(role)),
        None => ty.to_string(),
    }
}

fn generics_text(generics: &[GenericParam]) -> String {
    if generics.is_empty() {
        return String::new();
    }
    let parts = generics
        .iter()
        .map(|parameter| {
            let name = match &parameter.kind {
                GenericParamKind::Type => parameter.name.clone(),
                GenericParamKind::Const { domain } => {
                    format!("const {}: {}", parameter.name, type_text(domain))
                }
            };
            let bounds =
                parameter.bound.iter().chain(&parameter.bounds).map(type_text).collect::<Vec<_>>();
            if bounds.is_empty() { name } else { format!("{name}: {}", bounds.join(" + ")) }
        })
        .collect::<Vec<_>>();
    format!("[{}]", parts.join(", "))
}

fn struct_field(field: &StructField) -> FieldSignature {
    let role = match field.role {
        StructFieldRole::Value => "value",
        StructFieldRole::Erg => "erg",
        StructFieldRole::Abs => "abs",
        StructFieldRole::Ins => "ins",
    };
    FieldSignature { role: role.to_owned(), name: field.name.clone(), ty: type_text(&field.ty) }
}

fn pack_field(field: &PackField) -> FieldSignature {
    FieldSignature {
        role: role_text(&field.role).to_owned(),
        name: field.name.clone(),
        ty: format!("{} @{}", type_text(&field.ty), field.offset),
    }
}

fn variant(variant: &crate::ast::EnumVariant) -> VariantSignature {
    let payload = match &variant.payload {
        EnumPayload::Unit => String::new(),
        EnumPayload::Tuple(types) => {
            format!("({})", types.iter().map(type_text).collect::<Vec<_>>().join(", "))
        }
        EnumPayload::Struct(fields) => format!(
            " {{ {} }}",
            fields
                .iter()
                .map(|field| format!("{}: {}", field.name, type_text(&field.ty)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    VariantSignature { name: variant.name.clone(), payload }
}
