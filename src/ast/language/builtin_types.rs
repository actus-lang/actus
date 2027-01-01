#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuiltinType {
    Int,
    Bool,
    String,
    Buffer,
    Array,
    Map,
    VolatileAddress,
    VolatileWriteAddress,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimitiveType {
    Integer { signed: bool, width: u8 },
    Float { width: u8 },
    Void,
}

pub fn primitive_type(name: &str) -> Option<PrimitiveType> {
    if let Some((prefix, digits)) = name.split_at_checked(1)
        && matches!(prefix, "u" | "i")
        && let Ok(width) = digits.parse::<u16>()
        && (1..=128).contains(&width)
    {
        return Some(PrimitiveType::Integer { signed: prefix == "i", width: width as u8 });
    }
    match name {
        "Usize" => Some(PrimitiveType::Integer { signed: false, width: 64 }),
        "f32" => Some(PrimitiveType::Float { width: 32 }),
        "f64" => Some(PrimitiveType::Float { width: 64 }),
        "Void" => Some(PrimitiveType::Void),
        _ => None,
    }
}

/// Whether `name` is a scalar type of the language: `Int`, `Bool`, `Usize`, an integer of a fixed
/// width or a float. A scalar is a value without ownership state (ADR-0126).
/// REQ-COPY-0017
pub(crate) fn names_scalar_type(name: &str) -> bool {
    matches!(name, "Int" | "Bool")
        || primitive_type(name).is_some_and(|primitive| primitive != PrimitiveType::Void)
}

/// Whether `name` is a type of the language whose values have no ownership state: a scalar, or a
/// `String`, the address of a text that nobody makes, changes or ends. Every read copies it.
/// REQ-COPY-0017, REQ-COPY-0034
pub(crate) fn names_value_type(name: &str) -> bool {
    names_scalar_type(name) || name == "String"
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BuiltinTypeSpec {
    pub name: &'static str,
    pub status: RegistryStatus,
}

impl BuiltinType {
    pub const fn spec(self) -> BuiltinTypeSpec {
        match self {
            Self::Int => BuiltinTypeSpec { name: "Int", status: RegistryStatus::Active },
            Self::Bool => BuiltinTypeSpec { name: "Bool", status: RegistryStatus::Active },
            Self::String => BuiltinTypeSpec { name: "String", status: RegistryStatus::Active },
            Self::Buffer => BuiltinTypeSpec { name: "Buffer", status: RegistryStatus::Active },
            Self::Array => BuiltinTypeSpec { name: "Array", status: RegistryStatus::Active },
            Self::Map => BuiltinTypeSpec { name: "Map", status: RegistryStatus::Active },
            Self::VolatileAddress => {
                BuiltinTypeSpec { name: "VolatileAddress", status: RegistryStatus::Active }
            }
            Self::VolatileWriteAddress => {
                BuiltinTypeSpec { name: "VolatileWriteAddress", status: RegistryStatus::Active }
            }
        }
    }
}

pub fn lookup_builtin_type(name: &str) -> Option<BuiltinType> {
    match name {
        "Int" => Some(BuiltinType::Int),
        "Bool" => Some(BuiltinType::Bool),
        "String" => Some(BuiltinType::String),
        "Buffer" => Some(BuiltinType::Buffer),
        "Array" => Some(BuiltinType::Array),
        "Map" => Some(BuiltinType::Map),
        "VolatileAddress" => Some(BuiltinType::VolatileAddress),
        "VolatileWriteAddress" => Some(BuiltinType::VolatileWriteAddress),
        _ => None,
    }
}
use crate::ast::RegistryStatus;
