use super::*;

impl ProgramLayouts<'_> {
    pub(super) fn niche_option_layout(
        &self,
        type_name: &TypeName,
    ) -> Option<super::super::super::super::abi::BackendEnumLayout> {
        if !self.is_niche_pointer_option(type_name) {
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

    /// Whether `type_name` is an `Option` of a view that is one address, null for `None`. A view
    /// of a `Buffer` is its header, and a view of an enum without payloads is its tag.
    /// REQ-CG-0032, REQ-CG-0045, REQ-CG-0069
    pub(super) fn is_niche_pointer_option(&self, type_name: &TypeName) -> bool {
        if type_name.language_enum() != Some(LanguageEnum::Option) {
            return false;
        }
        let payload = &type_name.arguments[0];
        payload.reference_role.is_some()
            && !payload.is_language_type("Buffer")
            && !self.is_tag(payload)
    }

    /// Whether a value of `type_name` is a tag and nothing else: an enum whose variants store no
    /// payload.
    /// REQ-CG-0069
    pub(super) fn is_tag(&self, type_name: &TypeName) -> bool {
        match type_name.language_enum() {
            Some(LanguageEnum::Option) => false,
            Some(LanguageEnum::Result) => type_name.arguments.iter().all(TypeName::holds_nothing),
            None => self.enums.get(type_name.name.as_str()).is_some_and(|definition| {
                let payloads = definition.variants.iter().map(|variant| &variant.payload);
                payloads.into_iter().all(|payload| matches!(payload, EnumPayload::Unit))
            }),
        }
    }
}
