//! What the types of a program declare: which slots a value has and how each one holds its part.

use std::collections::BTreeMap;

use crate::ast::{
    DeclarationId, DeclarationIdentity, EnumDef, EnumPayload, GenericParam, HeldType, Holding,
    PackDecl, Program, StructDef, StructFieldRole, TopLevelDecl, TypeId, TypeName,
    builtin_enum_definitions,
};
use crate::lexer::SourceSpan;
use crate::semantic::TypeSubstitution;

/// The declarations that the bodies of one program name.
pub(super) struct Declarations<'p> {
    structs: BTreeMap<DeclarationId, &'p StructDef>,
    packs: BTreeMap<DeclarationId, &'p PackDecl>,
    enums: BTreeMap<DeclarationId, &'p EnumDef>,
    /// The enums that the language declares.
    language_enums: Vec<EnumDef>,
    /// The constants, by the name that the program reads each of them under.
    constants: BTreeMap<&'p str, DeclarationId>,
}

impl<'p> Declarations<'p> {
    pub(super) fn of(program: &'p Program) -> Self {
        let mut found = Self {
            structs: BTreeMap::new(),
            packs: BTreeMap::new(),
            enums: BTreeMap::new(),
            language_enums: builtin_enum_definitions(),
            constants: BTreeMap::new(),
        };
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Struct(value) => {
                    found.structs.extend(value.identity.map(|identity| (identity, value)));
                }
                TopLevelDecl::Pack(value) => {
                    found.packs.extend(value.identity.map(|identity| (identity, value)));
                }
                TopLevelDecl::Enum(value) => {
                    found.enums.extend(value.identity.map(|identity| (identity, value)));
                }
                TopLevelDecl::Constant(value) => {
                    let identity = value.identity.map(|identity| (value.name.as_str(), identity));
                    found.constants.extend(identity);
                }
                _ => {}
            }
        }
        found
    }

    pub(super) fn constant(&self, name: &str) -> Option<DeclarationId> {
        self.constants.get(name).copied()
    }

    /// What the field `field` of a value of the type `owner` holds: the type with the type
    /// arguments of the owner, and the holding that the field declares. A field of a pack is a
    /// scalar, and its storage has a name like a field.
    pub(super) fn field(&self, owner: TypeId, field: &str) -> Option<HeldType> {
        if let Some(pack) = self.packs.get(&owner.declaration()) {
            let declared = pack.fields.iter().find(|declared| declared.name == field);
            let storage = (pack.storage_name == field).then(|| pack.storage.type_name());
            let declared = declared.map(|declared| &declared.ty).or(storage)?;
            return HeldType::of(declared).ok().map(HeldType::owned);
        }
        let declaration = self.structs.get(&owner.declaration())?;
        let declared = declaration.fields.iter().find(|declared| declared.name == field)?;
        let held = applied(&declared.ty, &declaration.generic_parameters, owner)?;
        let holding = match declared.role {
            StructFieldRole::Abs => Holding::Observed,
            StructFieldRole::Ins => Holding::Lent,
            StructFieldRole::Erg | StructFieldRole::Value => held.holding,
        };
        Some(HeldType { holding, ..held })
    }

    /// The place of the variant `name` in the declaration of the enum `owner`.
    pub(super) fn variant(&self, owner: TypeId, name: &str) -> Option<usize> {
        let variants = &self.enumeration(owner)?.variants;
        variants.iter().position(|variant| variant.name == name)
    }

    fn enumeration(&self, owner: TypeId) -> Option<&EnumDef> {
        match owner.declaration().identity() {
            DeclarationIdentity::Builtin { name } => {
                self.language_enums.iter().find(|declared| declared.name == *name)
            }
            _ => self.enums.get(&owner.declaration()).copied(),
        }
    }

    /// What the payload slot `slot` of the variant `variant` of a value of the type `owner` holds,
    /// both by their place in the declaration.
    pub(super) fn payload(&self, owner: TypeId, variant: usize, slot: usize) -> Option<HeldType> {
        let declaration = self.enumeration(owner)?;
        let written = match &declaration.variants.get(variant)?.payload {
            EnumPayload::Unit => return None,
            EnumPayload::Tuple(slots) => slots.get(slot)?,
            EnumPayload::Struct(fields) => &fields.get(slot)?.ty,
        };
        applied(written, &declaration.generic_parameters, owner)
    }
}

/// `written`, the type of a slot of a declaration with the type parameters `parameters`, in the
/// type `owner` that gives them its arguments.
fn applied(written: &TypeName, parameters: &[GenericParam], owner: TypeId) -> Option<HeldType> {
    let place = SourceSpan::new(0, 0);
    let given = owner.arguments().iter().map(|held| held.type_name(place)).collect::<Vec<_>>();
    let given = TypeSubstitution::for_type("", parameters, &given, place).ok()?;
    HeldType::of(&given.apply(written)).ok()
}
