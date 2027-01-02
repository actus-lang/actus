//! What the types of a program declare: which slots a value has, how each one holds its part, and
//! which types have a drop contract.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    DeclarationId, DeclarationIdentity, EnumDef, EnumPayload, GenericParam, HeldType, Holding,
    PackDecl, StructDef, StructFieldRole, TopLevelDecl, TypeId, TypeName, builtin_enum_definitions,
};
use crate::lexer::SourceSpan;
use crate::semantic::{Analysis, TypeSubstitution};

use super::place::{Part, Projection};

/// The declarations that the bodies of one program name.
pub struct Declarations<'p> {
    structs: BTreeMap<DeclarationId, &'p StructDef>,
    packs: BTreeMap<DeclarationId, &'p PackDecl>,
    enums: BTreeMap<DeclarationId, &'p EnumDef>,
    /// The enums that the language declares.
    language_enums: Vec<EnumDef>,
    /// The constants, by the name that the program reads each of them under.
    constants: BTreeMap<&'p str, DeclarationId>,
    /// The types that a drop contract is performed for.
    contracts: BTreeSet<TypeId>,
}

impl<'p> Declarations<'p> {
    /// The declarations of the program that `analysis` judged.
    pub fn of(analysis: &'p Analysis) -> Self {
        let mut found = Self {
            structs: BTreeMap::new(),
            packs: BTreeMap::new(),
            enums: BTreeMap::new(),
            language_enums: builtin_enum_definitions(),
            constants: BTreeMap::new(),
            contracts: analysis.callees.drop_contracts().collect(),
        };
        for declaration in &analysis.program.declarations {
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

    /// The types that a drop contract is performed for.
    /// REQ-CLEAN-0104
    pub(crate) fn contracts(&self) -> impl Iterator<Item = TypeId> + '_ {
        self.contracts.iter().copied()
    }

    /// Whether a drop contract is performed for `ty`, with any type arguments.
    pub(super) fn has_contract(&self, ty: TypeId) -> bool {
        self.contracts.iter().any(|contract| contract.declaration() == ty.declaration())
    }

    /// Whether the storage of a value of the type `ty` holds only zeroes when the value has ended.
    /// REQ-CLEAN-0078
    pub(crate) fn is_zero_on_drop(&self, ty: TypeId) -> bool {
        self.structs.get(&ty.declaration()).is_some_and(|declared| declared.is_zero_on_drop())
    }

    /// Whether the type `ty` is a pack, whose fields are bits of one number.
    pub(super) fn is_pack(&self, ty: TypeId) -> bool {
        self.packs.contains_key(&ty.declaration())
    }

    pub(super) fn constant(&self, name: &str) -> Option<DeclarationId> {
        self.constants.get(name).copied()
    }

    /// What the field `field` of a value of the type `owner` holds: the type with the type
    /// arguments of the owner, and the holding that the field declares. A field of a pack is a
    /// scalar, and its storage has a name like a field.
    pub(crate) fn field(&self, owner: TypeId, field: &str) -> Option<HeldType> {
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

    /// The fields of a value of the type `owner`, or the payload slots of each of its variants, in
    /// the order of the declaration. An enum holds the slots of one variant at a time.
    pub(crate) fn slots(&self, owner: TypeId) -> Vec<Projection> {
        if let Some(declaration) = self.structs.get(&owner.declaration()) {
            let names = declaration.fields.iter().map(|field| &field.name);
            let slots = names.filter_map(|name| {
                let held = self.field(owner, name)?;
                Some(Projection { part: Part::Field { name: name.clone() }, held })
            });
            return slots.collect();
        }
        let variants = self.enumeration(owner).map_or(0, |declaration| declaration.variants.len());
        let slots = (0..variants).flat_map(|variant| {
            (0..).map_while(move |slot| {
                let held = self.payload(owner, variant, slot)?;
                Some(Projection { part: Part::Payload { variant, slot }, held })
            })
        });
        slots.collect()
    }

    /// Whether a value of the type `ty` is an arena or owns one, at any depth: in a field, a
    /// payload, an element or a box.
    /// REQ-OWN-0042
    pub(super) fn holds_arena(&self, ty: TypeId) -> bool {
        let (mut seen, mut waiting) = (BTreeSet::from([ty]), vec![ty]);
        while let Some(ty) = waiting.pop() {
            let whole = HeldType { ty, holding: Holding::Owned };
            if whole.language_name() == Some("Arena") {
                return true;
            }
            let mut parts = self.slots(ty).into_iter().map(|slot| slot.held).collect::<Vec<_>>();
            if parts.is_empty() {
                // The elements of an array, and the contents of a box.
                parts.extend_from_slice(ty.arguments());
            }
            let owned = parts.iter().filter(|held| held.holding == Holding::Owned);
            waiting.extend(owned.map(|held| held.ty).filter(|part| seen.insert(*part)));
        }
        false
    }

    /// The place of the variant `name` in the declaration of the enum `owner`.
    pub(crate) fn variant(&self, owner: TypeId, name: &str) -> Option<usize> {
        let variants = &self.enumeration(owner)?.variants;
        variants.iter().position(|variant| variant.name == name)
    }

    /// The name of the variant `variant`, by its place in the declaration of the enum `owner`.
    pub(crate) fn variant_name(&self, owner: TypeId, variant: usize) -> Option<&str> {
        let variant = self.enumeration(owner)?.variants.get(variant)?;
        Some(&variant.name)
    }

    pub(super) fn is_enum(&self, ty: TypeId) -> bool {
        self.enumeration(ty).is_some()
    }

    /// Whether `ty` is an enum in which no variant has a payload. Its value is one word, which is
    /// read like a scalar where a comparison or a call needs it before a later part changes it.
    /// REQ-CG-0116
    pub(super) fn is_plain_enum(&self, ty: TypeId) -> bool {
        self.enumeration(ty).is_some_and(|declaration| {
            declaration.variants.iter().all(|variant| matches!(variant.payload, EnumPayload::Unit))
        })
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
    pub(crate) fn payload(&self, owner: TypeId, variant: usize, slot: usize) -> Option<HeldType> {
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
