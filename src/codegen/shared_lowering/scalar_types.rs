use crate::ast::TypeName;

fn scalar_integer_type_name(name: &str) -> Option<(bool, u8)> {
    match crate::ast::primitive_type(name) {
        Some(crate::ast::PrimitiveType::Integer { signed, width }) => Some((signed, width)),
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
