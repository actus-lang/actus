use crate::ast::TypeName;

pub(super) fn parse_integer(value: &str) -> Option<u64> {
    let (negative, digits) =
        value.strip_prefix('-').map_or((false, value), |digits| (true, digits));
    let magnitude = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
        .map(|hex| u64::from_str_radix(hex, 16).ok())
        .unwrap_or_else(|| digits.parse().ok())?;
    Some(if negative { 0u64.wrapping_sub(magnitude) } else { magnitude })
}

pub(super) fn scalar_integer_type(type_name: &TypeName) -> Option<(bool, u8)> {
    scalar_integer_type_name(&type_name.name)
}

fn scalar_integer_type_name(name: &str) -> Option<(bool, u8)> {
    match crate::ast::primitive_type(name) {
        Some(crate::ast::PrimitiveType::Integer { signed, width }) if width <= 64 => {
            Some((signed, width))
        }
        _ if name == "Int" => Some((true, 32)),
        _ => None,
    }
}

pub(super) fn scalar_backend_type(type_name: &TypeName) -> Option<super::super::BackendValueType> {
    scalar_backend_type_name(&type_name.name)
}

/// How the back end holds a value of the integer or float type of the language that `name`
/// spells; `None` for every other name. The name alone decides, so no type is made of it.
pub(super) fn scalar_backend_type_name(name: &str) -> Option<super::super::BackendValueType> {
    if let Some(crate::ast::PrimitiveType::Float { width }) = crate::ast::primitive_type(name) {
        return Some(super::super::BackendValueType::Float { width });
    }
    let (signed, width) = scalar_integer_type_name(name)?;
    Some(super::super::BackendValueType::Integer { signed, width })
}

pub(super) fn backend_value_type(
    layouts: &(impl super::super::BackendLayoutProvider + ?Sized),
    type_name: &TypeName,
) -> Option<super::super::BackendValueType> {
    if type_name.reference_role.is_some() {
        let tag = view_as_tag(layouts, type_name);
        return Some(tag.unwrap_or(super::super::BackendValueType::Pointer));
    }
    if type_name.name == "Bool" {
        return Some(super::super::BackendValueType::Bool);
    }
    if let Some(scalar) = scalar_backend_type(type_name) {
        return Some(scalar);
    }
    let layout = layouts.layout_for(type_name)?;
    if matches!(type_name.name.as_str(), "VolatileAddress" | "VolatileWriteAddress") {
        return Some(super::super::BackendValueType::Pointer);
    }
    if type_name.name == "Region" {
        return Some(super::super::BackendValueType::Region { layout });
    }
    if matches!(type_name.name.as_str(), "Arena" | "Buffer" | "String")
        || type_name.boxed_contents().is_some()
    {
        return Some(super::super::BackendValueType::Pointer);
    }
    if let Some(layout) = layouts.enum_layout_for(type_name) {
        if layout.niche_pointer {
            return Some(super::super::BackendValueType::NichePointerOption {
                layout: layout.layout,
            });
        }
        if layout.is_tag() {
            return Some(super::super::BackendValueType::Integer { signed: false, width: 32 });
        }
        return Some(super::super::BackendValueType::Enum { layout });
    }
    Some(super::super::BackendValueType::Aggregate { layout })
}

/// How a field or a payload of type `ty` stores its value, and what the value is when it is read.
/// A view (`indirect` for an `abs` field) is stored as the address of the place it observes, and
/// read as the value in that place; a view of a `Buffer` is stored as its header, and read as the
/// address of that; a view of an enum without payloads is its tag, which cannot change while the
/// enum is observed.
/// REQ-CG-0043, REQ-CG-0045, REQ-CG-0069, REQ-VIEW-0018
pub(super) fn slot_types(
    layouts: &(impl super::super::BackendLayoutProvider + ?Sized),
    ty: &TypeName,
    indirect: bool,
) -> Option<(super::super::BackendValueType, super::super::BackendValueType)> {
    use super::super::BackendValueType::{Aggregate, Enum, NichePointerOption, Pointer};
    if !indirect && ty.reference_role.is_none() {
        return backend_value_type(layouts, ty).map(|declared| (declared, declared));
    }
    if let Some(tag) = view_as_tag(layouts, ty) {
        return Some((tag, tag));
    }
    if ty.is_language_type("Buffer") {
        let layout = super::super::signature::view_header_layout(layouts)?;
        return Some((Aggregate { layout }, Pointer));
    }
    let viewed = TypeName { reference_role: None, ..ty.clone() };
    Some(match backend_value_type(layouts, &viewed)? {
        // The address that an `Option` of a view is, is itself the value.
        declared @ NichePointerOption { .. } => (declared, declared),
        declared @ (Aggregate { .. } | Enum { .. }) => (Pointer, declared),
        _ => (Pointer, Pointer),
    })
}

/// The tag that a view of a value of type `viewed` is, for an enum without payloads.
/// REQ-CG-0069
fn view_as_tag(
    layouts: &(impl super::super::BackendLayoutProvider + ?Sized),
    viewed: &TypeName,
) -> Option<super::super::BackendValueType> {
    let layout = layouts.enum_layout_for(&TypeName { reference_role: None, ..viewed.clone() })?;
    let tag = super::super::BackendValueType::Integer { signed: false, width: 32 };
    layout.is_tag().then_some(tag)
}

pub(super) fn integer_value_fits(value: u64, signed: bool, width: u8) -> bool {
    if signed {
        width == 64 || value <= ((1u64 << (width - 1)) - 1)
    } else {
        width == 64 || value <= ((1u64 << width) - 1)
    }
}
