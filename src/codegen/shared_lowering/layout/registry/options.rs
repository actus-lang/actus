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

pub(super) fn is_niche_pointer_option(type_name: &TypeName) -> bool {
    type_name.name == "Option"
        && type_name.arguments.len() == 1
        && matches!(type_name.arguments[0].reference_role, Some(Role::Abs | Role::Ins))
}

pub(super) fn niche_option_variant(type_name: &TypeName, variant: &str) -> Option<(u32, bool)> {
    is_niche_pointer_option(type_name).then(|| niche_pointer_variant(variant)).flatten()
}

pub(super) fn niche_pointer_variant(variant: &str) -> Option<(u32, bool)> {
    match variant {
        "None" => Some((0, true)),
        "Some" => Some((1, false)),
        _ => None,
    }
}
