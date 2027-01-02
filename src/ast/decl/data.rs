use crate::ast::expr::Expr;
use crate::lexer::SourceSpan;

use super::super::language::{PrimitiveType, primitive_type};
use super::DeclarationId;
use super::callable::{MetaAttribute, Repr};
use super::types::{GenericParam, Role, TypeName};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnumDef {
    pub is_open: bool,
    pub doc: Option<String>,
    pub name: String,
    pub generic_parameters: Vec<GenericParam>,
    pub metadata: Vec<MetaAttribute>,
    pub variants: Vec<EnumVariant>,
    /// The identity of this declaration, set by plan annotation (REQ-TYPE-0025).
    pub identity: Option<super::DeclarationId>,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnumVariant {
    pub doc: Option<String>,
    pub name: String,
    pub payload: EnumPayload,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EnumPayload {
    Unit,
    Tuple(Vec<TypeName>),
    Struct(Vec<EnumField>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnumField {
    pub doc: Option<String>,
    pub name: String,
    pub ty: TypeName,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructDef {
    pub is_open: bool,
    pub doc: Option<String>,
    pub name: String,
    pub generic_parameters: Vec<GenericParam>,
    pub metadata: Vec<MetaAttribute>,
    pub fields: Vec<StructField>,
    /// The identity of this declaration, set by plan annotation (REQ-TYPE-0025).
    pub identity: Option<super::DeclarationId>,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructField {
    pub doc: Option<String>,
    pub role: StructFieldRole,
    pub name: String,
    pub ty: TypeName,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackDecl {
    pub is_open: bool,
    pub doc: Option<String>,
    pub name: String,
    pub storage_name: String,
    pub storage_doc: Option<String>,
    pub storage: PackStorage,
    pub metadata: Vec<MetaAttribute>,
    pub endianness: LayoutEndianness,
    pub fields: Vec<PackField>,
    /// REQ-CG-0048: the identities given to the nodes of the default values of the fields.
    pub node_ids: crate::ast::NodeIds,
    /// The identity of this declaration, set by plan annotation (REQ-TYPE-0025).
    pub identity: Option<super::DeclarationId>,
    pub span: SourceSpan,
}

impl StructDef {
    pub fn is_volatile(&self) -> bool {
        self.metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Volatile))
    }

    pub fn is_zero_on_drop(&self) -> bool {
        self.metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::ZeroOnDrop))
    }

    pub fn is_copy(&self) -> bool {
        self.metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Copy))
    }

    pub fn repr(&self) -> Option<Repr> {
        self.metadata
            .iter()
            .filter_map(|attribute| match attribute {
                MetaAttribute::Repr(repr) => Some(*repr),
                _ => None,
            })
            .reduce(Repr::combine)
    }
}

impl EnumDef {
    pub fn is_copy(&self) -> bool {
        self.metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Copy))
    }

    pub fn repr(&self) -> Option<Repr> {
        self.metadata
            .iter()
            .filter_map(|attribute| match attribute {
                MetaAttribute::Repr(repr) => Some(*repr),
                _ => None,
            })
            .reduce(Repr::combine)
    }
}

impl PackDecl {
    pub fn is_copy(&self) -> bool {
        self.metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::Copy))
    }

    pub fn layout_identity(&self) -> String {
        let fields = self
            .fields
            .iter()
            .map(|field| {
                format!(
                    "{}:{}:{}@{}",
                    field_role_name(&field.role),
                    field.name,
                    field.ty.spelling_key(),
                    field.offset
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{}|storage={}|layout={:?}|fields=[{}]",
            self.name,
            self.storage.type_name().spelling_key(),
            self.endianness,
            fields
        )
    }

    /// The byte of the storage at which the elements of the array field `name` lie as those of an
    /// array do: each is the bytes of a number of its type, at an address that is aligned for it
    /// wherever a pack of this type lies.
    /// `None` for any other field: its elements are bits of the storage and no array in memory.
    /// REQ-CG-0076, REQ-VIEW-0120
    pub fn array_place(&self, name: &str) -> Option<u32> {
        let field = self.fields.iter().find(|field| field.name == name)?;
        let [element, capacity] = field.ty.arguments.as_slice() else { return None };
        let Some(PrimitiveType::Integer { width, .. }) = primitive_type(&element.name) else {
            return None;
        };
        let (width, first) = (u32::from(width), u32::from(field.offset));
        let size = capacity.name.parse::<u32>().ok()?.checked_mul(width / 8)?;
        // The first byte of a number that has more than one is its lowest.
        let ordered = width == 8 || self.endianness == LayoutEndianness::Little;
        let is_number = width >= 8 && width.is_power_of_two() && first.is_multiple_of(8);
        if !is_number || !ordered {
            return None;
        }
        let place = match self.endianness {
            LayoutEndianness::Little => first / 8,
            LayoutEndianness::Big => {
                let capacity = u32::try_from(self.storage.byte_capacity()?).ok()?;
                capacity.checked_sub(first / 8 + size)?
            }
        };
        let alignment = u64::from(width / 8);
        let is_aligned = self.storage.alignment_bytes()?.is_multiple_of(alignment)
            && u64::from(place).is_multiple_of(alignment);
        is_aligned.then_some(place)
    }
}

/// Frontend-owned representation of a pack's physical storage contract.
///
/// `ByteArray` is accepted by the frontend and semantic layers as an inline,
/// bounded multi-word representation. Native lowering remains a later gate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackStorage {
    Scalar(TypeName),
    ByteArray { type_name: TypeName, element: TypeName, capacity: u64 },
}

impl PackStorage {
    pub fn type_name(&self) -> &TypeName {
        match self {
            Self::Scalar(type_name) | Self::ByteArray { type_name, .. } => type_name,
        }
    }

    pub fn span(&self) -> SourceSpan {
        self.type_name().span
    }

    pub fn canonical_key(&self) -> String {
        self.type_name().canonical_key()
    }

    pub fn byte_capacity(&self) -> Option<u64> {
        match self {
            Self::ByteArray { capacity, .. } => Some(*capacity),
            Self::Scalar(type_name) => {
                primitive_type(&type_name.name).and_then(|primitive| match primitive {
                    PrimitiveType::Integer { width, .. } if width.is_multiple_of(8) => {
                        Some(u64::from(width / 8))
                    }
                    _ => None,
                })
            }
        }
    }

    pub fn bit_capacity(&self) -> Option<u64> {
        self.byte_capacity()?.checked_mul(8)
    }

    pub fn alignment_bytes(&self) -> Option<u64> {
        match self {
            Self::ByteArray { .. } => Some(1),
            Self::Scalar(type_name) => {
                primitive_type(&type_name.name).and_then(|primitive| match primitive {
                    PrimitiveType::Integer { width, .. } if width.is_multiple_of(8) => {
                        Some(u64::from(width / 8))
                    }
                    _ => None,
                })
            }
        }
    }
}

fn field_role_name(role: &Role) -> &'static str {
    match role {
        Role::Erg => "erg",
        Role::Abs => "abs",
        Role::Dat => "dat",
        Role::Ins => "ins",
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackField {
    pub doc: Option<String>,
    pub role: Role,
    pub name: String,
    pub ty: TypeName,
    pub offset: u16,
    pub offset_name: Option<String>,
    pub default_value: Option<Expr>,
    pub span: SourceSpan,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutEndianness {
    Little,
    Big,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializeDecl {
    pub is_open: bool,
    pub doc: Option<String>,
    pub name: String,
    pub source_type: TypeName,
    pub endianness: LayoutEndianness,
    pub sections: Vec<SerializeSection>,
    pub span: SourceSpan,
    /// The identity of this declaration, set by plan annotation (REQ-CG-0089).
    pub identity: Option<DeclarationId>,
}

impl SerializeDecl {
    /// REQ-CG-0089: the identity of `verb`, a verb that the compiler makes for the contract: that
    /// of a verb of the name in the module of the contract.
    pub(crate) fn verb_identity(&self, verb: &str) -> Option<DeclarationId> {
        self.identity.and_then(|contract| contract.beside(verb))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SerializeSection {
    Version { ty: TypeName, offset: u16, span: SourceSpan },
    Payload { offset: u16, length: u16, span: SourceSpan },
    Checksum { start: u16, end: u16, offset: u16, span: SourceSpan },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StructFieldRole {
    Value,
    Erg,
    Abs,
    Ins,
}
