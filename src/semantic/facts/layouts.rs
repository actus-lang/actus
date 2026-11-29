use crate::ast::{
    LayoutEndianness, PackDecl, PackField, PackStorage, PrimitiveType, Program, Role,
    SerializeDecl, SerializeSection, TopLevelDecl, primitive_type,
};
use crate::lexer::SourceSpan;

use super::type_label::type_label;

/// A `pack` declaration with its storage and field layout.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackFact {
    pub name: String,
    pub storage: String,
    pub storage_bits: Option<u64>,
    pub storage_bytes: Option<u64>,
    pub storage_capacity: Option<u64>,
    pub endianness: LayoutEndianness,
    pub span: SourceSpan,
    pub fields: Vec<PackFieldFact>,
}

/// One field of a pack. `width` is the number of bits the field occupies when
/// it is known; `element_type` and `count` describe an indexed field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackFieldFact {
    pub name: String,
    pub role: Role,
    pub type_name: String,
    pub element_type: Option<String>,
    pub count: Option<u32>,
    pub offset: u16,
    pub offset_name: Option<String>,
    pub width: Option<u16>,
    pub span: SourceSpan,
}

/// A `serialize` contract and its byte-level sections.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializationFact {
    pub name: String,
    pub source_type: String,
    pub endianness: LayoutEndianness,
    pub span: SourceSpan,
    pub sections: Vec<SerializationSectionFact>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SerializationSectionFact {
    Version { type_name: String, offset: u16, span: SourceSpan },
    Payload { offset: u16, length: u16, span: SourceSpan },
    Checksum { start: u16, end: u16, offset: u16, span: SourceSpan },
}

/// The lowercase word every front end prints for a layout byte order.
pub fn layout_endianness_label(endianness: LayoutEndianness) -> &'static str {
    match endianness {
        LayoutEndianness::Little => "little",
        LayoutEndianness::Big => "big",
    }
}

pub(super) fn pack_facts(program: &Program) -> Vec<PackFact> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Pack(pack) => Some(pack_fact(pack)),
            _ => None,
        })
        .collect()
}

pub(super) fn serialization_facts(program: &Program) -> Vec<SerializationFact> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Serialize(contract) => Some(serialization_fact(contract)),
            _ => None,
        })
        .collect()
}

fn pack_fact(pack: &PackDecl) -> PackFact {
    let (storage_bits, storage_bytes, storage_capacity) = pack_storage_sizes(&pack.storage);
    PackFact {
        name: pack.name.clone(),
        storage: type_label(pack.storage.type_name()),
        storage_bits,
        storage_bytes,
        storage_capacity,
        endianness: pack.endianness,
        span: pack.span,
        fields: pack.fields.iter().map(pack_field_fact).collect(),
    }
}

fn integer_width(type_name: &str) -> Option<u8> {
    match primitive_type(type_name)? {
        PrimitiveType::Integer { width, .. } => Some(width),
        _ => None,
    }
}

fn pack_storage_sizes(storage: &PackStorage) -> (Option<u64>, Option<u64>, Option<u64>) {
    match storage {
        PackStorage::ByteArray { element, capacity, .. } => {
            let bits = integer_width(&element.name)
                .and_then(|width| u64::from(width).checked_mul(*capacity));
            (bits, Some(*capacity), Some(*capacity))
        }
        PackStorage::Scalar(type_name) => {
            let bits = integer_width(&type_name.name).map(u64::from);
            (bits, bits.map(|value| value / 8), None)
        }
    }
}

fn pack_field_fact(field: &PackField) -> PackFieldFact {
    let (width, element_type, count) = pack_field_shape(field);
    PackFieldFact {
        name: field.name.clone(),
        role: field.role.clone(),
        type_name: type_label(&field.ty),
        element_type,
        count,
        offset: field.offset,
        offset_name: field.offset_name.clone(),
        width,
        span: field.span,
    }
}

fn pack_field_shape(field: &PackField) -> (Option<u16>, Option<String>, Option<u32>) {
    if field.ty.name == "Array" && field.ty.arguments.len() == 2 {
        let element = &field.ty.arguments[0];
        let count = field.ty.arguments[1].name.parse::<u32>().ok();
        let width = integer_width(&element.name).and_then(|width| {
            count.and_then(|value| u16::from(width).checked_mul(u16::try_from(value).ok()?))
        });
        return (width, Some(type_label(element)), count);
    }
    (integer_width(&field.ty.name).map(u16::from), None, None)
}

fn serialization_fact(contract: &SerializeDecl) -> SerializationFact {
    SerializationFact {
        name: contract.name.clone(),
        source_type: type_label(&contract.source_type),
        endianness: contract.endianness,
        span: contract.span,
        sections: contract.sections.iter().map(serialization_section_fact).collect(),
    }
}

fn serialization_section_fact(section: &SerializeSection) -> SerializationSectionFact {
    match section {
        SerializeSection::Version { ty, offset, span } => SerializationSectionFact::Version {
            type_name: type_label(ty),
            offset: *offset,
            span: *span,
        },
        SerializeSection::Payload { offset, length, span } => {
            SerializationSectionFact::Payload { offset: *offset, length: *length, span: *span }
        }
        SerializeSection::Checksum { start, end, offset, span } => {
            SerializationSectionFact::Checksum {
                start: *start,
                end: *end,
                offset: *offset,
                span: *span,
            }
        }
    }
}
