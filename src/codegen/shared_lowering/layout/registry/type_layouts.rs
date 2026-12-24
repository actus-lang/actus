//! The layout of every type that a value can have.

use super::*;

impl ProgramLayouts<'_> {
    /// REQ-CG-0022, BUG-0228: the neutral layout of every type that analysis
    /// accepts as a value: a scalar, a handle, an array, a struct, a pack, a
    /// declared enum, `Option[T]` and `Result[T, E]`, so a struct field, an
    /// array element or an enum payload of any of them is stored by value.
    /// Each type is laid out once.
    pub(super) fn type_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        let normalized = self.normalize_type_name(type_name);
        if let Some(layout) = self.laid_out.borrow().get(&normalized) {
            return Some(*layout);
        }
        let layout = self.new_layout(&normalized, visiting)?;
        self.laid_out.borrow_mut().insert(normalized, layout);
        Some(layout)
    }

    fn new_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        if matches!(
            type_name.name.as_str(),
            "Arena" | "Buffer" | "Region" | "String" | "VolatileAddress" | "VolatileWriteAddress"
        ) || self.is_niche_pointer_option(type_name)
            || type_name.boxed_contents().is_some()
        {
            return Some(self.pointer_layout());
        }
        if type_name.name == "Int" {
            return Some(Self::scalar_layout(4));
        }
        if type_name.name == "Bool" {
            return Some(Self::scalar_layout(1));
        }
        if let Some(primitive) = primitive_type(&type_name.name) {
            return match primitive {
                crate::ast::PrimitiveType::Integer { width, .. } => Self::integer_layout(width),
                crate::ast::PrimitiveType::Float { width } => {
                    (width % 8 == 0).then(|| Self::scalar_layout(u32::from(width / 8)))
                }
                crate::ast::PrimitiveType::Void => Some(Self::scalar_layout(0)),
            };
        }
        if type_name.name == "Array" {
            return self.array_layout(type_name, visiting);
        }
        match type_name.language_enum() {
            Some(LanguageEnum::Option) => {
                return self.generic_option_layout(type_name, visiting).map(|layout| layout.layout);
            }
            Some(LanguageEnum::Result) => return self.stored_result_layout(type_name, visiting),
            None => {}
        }
        if self
            .structs
            .get(type_name.name.as_str())
            .is_some_and(|definition| !definition.generic_parameters.is_empty())
        {
            return self.generic_struct_layout(type_name, visiting);
        }
        if self.enums.contains_key(type_name.name.as_str()) {
            return self.named_enum_layout(type_name, visiting).map(|layout| layout.layout);
        }
        if let Some(pack) = self.packs.get(type_name.name.as_str()) {
            return self.type_layout(pack.storage.type_name(), visiting);
        }
        self.struct_layout(&type_name.name, visiting)
    }
}
