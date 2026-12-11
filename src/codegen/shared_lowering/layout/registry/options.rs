use super::*;

impl ProgramLayouts<'_> {
    pub(super) fn niche_option_layout(
        &self,
        type_name: &TypeName,
    ) -> Option<super::super::super::super::abi::BackendEnumLayout> {
        if !is_niche_pointer_option(type_name) {
            return None;
        }
        Some(super::super::super::super::abi::BackendEnumLayout {
            layout: self.pointer_layout(),
            discriminant_offset: 0,
            discriminant_size: 4,
            payload_offset: 0,
            payload: None,
            niche_pointer: true,
        })
    }

    /// REQ-CG-0022: the layout of `Option[T]` with a payload stored by value.
    /// `visiting` holds the declarations whose layout is being computed, so an
    /// `Option` that holds the struct it is a field of has no layout instead of
    /// an endless recursion.
    pub(super) fn generic_option_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<super::super::super::super::abi::BackendEnumLayout> {
        let payload = self.payload_storage_layout(&type_name.arguments[0], visiting)?;
        let payload_offset = Self::align_up(4, payload.alignment)?;
        let alignment = 4u32.max(payload.alignment);
        Some(super::super::super::super::abi::BackendEnumLayout {
            layout: BackendLayout {
                size: Self::align_up(payload_offset.checked_add(payload.size)?, alignment)?,
                alignment,
            },
            discriminant_offset: 0,
            discriminant_size: 4,
            payload_offset,
            payload: Some(payload),
            niche_pointer: false,
        })
    }
}

/// Whether `type_name` is an `Option` of a view that is one address, null for `None`. A view of a
/// `Buffer` is its header.
/// REQ-CG-0032, REQ-CG-0045
pub(super) fn is_niche_pointer_option(type_name: &TypeName) -> bool {
    type_name.language_enum() == Some(LanguageEnum::Option)
        && matches!(type_name.arguments[0].reference_role, Some(Role::Abs | Role::Ins))
        && !type_name.arguments[0].is_language_type("Buffer")
}
