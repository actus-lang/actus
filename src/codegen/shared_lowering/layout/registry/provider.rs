use std::collections::BTreeSet;

use super::*;

impl BackendLayoutProvider for ProgramLayouts<'_> {
    fn layout_for(&self, type_name: &TypeName) -> Option<BackendLayout> {
        self.type_layout(type_name, &mut Vec::new())
    }

    fn element_layout_for(&self, type_name: &TypeName) -> Option<BackendLayout> {
        self.payload_storage_layout(type_name, &mut Vec::new())
    }

    fn is_pack(&self, type_name: &TypeName) -> bool {
        self.packs.contains_key(self.normalize_type_name(type_name).name.as_str())
    }

    fn holds_view(&self, type_name: &TypeName) -> bool {
        self.part_is_view(type_name)
    }

    fn type_key(&self, type_name: &TypeName) -> String {
        self.lookup_key(type_name)
    }

    fn enum_layout_for(
        &self,
        type_name: &TypeName,
    ) -> Option<super::super::super::super::abi::BackendEnumLayout> {
        let normalized = self.normalize_type_name(type_name);
        let type_name = &normalized;
        if let Some(layout) = self.niche_option_layout(type_name) {
            return Some(layout);
        }
        match type_name.language_enum() {
            Some(LanguageEnum::Option) => self.generic_option_layout(type_name, &mut Vec::new()),
            Some(LanguageEnum::Result) => self.result_layout(type_name, &mut Vec::new()),
            None => self.named_enum_layout(type_name, &mut Vec::new()),
        }
    }

    fn enum_variant(&self, type_name: &TypeName, variant: &str) -> Option<(u32, bool)> {
        let normalized = self.normalize_type_name(type_name);
        let type_name = &normalized;
        if let Some(language_enum) = type_name.language_enum() {
            let (_, tag) =
                language_variants(language_enum).into_iter().find(|(name, _)| *name == variant)?;
            return Some((tag, variant == "None"));
        }
        let definition = self.enums.get(type_name.name.as_str())?;
        let (index, definition) = definition
            .variants
            .iter()
            .enumerate()
            .find(|(_, candidate)| candidate.name == variant)?;
        Some((index as u32, matches!(definition.payload, EnumPayload::Unit)))
    }

    fn enum_variant_payload_fields(
        &self,
        type_name: &TypeName,
        variant: &str,
    ) -> Option<Vec<super::super::super::super::BackendEnumPayloadField>> {
        let normalized = self.normalize_type_name(type_name);
        if let Some(fields) = builtin_enum_payload_fields(self, &normalized, variant) {
            return fields;
        }
        named_enum_payload_fields(self, &normalized, variant)
    }

    fn type_for_layout(&self, layout: BackendLayout) -> Option<TypeName> {
        self.packs
            .values()
            .find_map(|definition| {
                let type_name = self.declaration_type_name(&definition.name, definition.span);
                (self.layout_for(&type_name) == Some(layout)).then_some(type_name)
            })
            .or_else(|| {
                self.structs.values().find_map(|definition| {
                    let type_name = self.declaration_type_name(&definition.name, definition.span);
                    (self.layout_for(&type_name) == Some(layout)).then_some(type_name)
                })
            })
    }

    /// The bits of a field, or of each element of an array field, as a number of the type and the
    /// width that the pack declares for it.
    /// REQ-CG-0070, REQ-CG-0075
    fn packed_field_for(
        &self,
        type_name: &TypeName,
        field_name: &str,
    ) -> Option<super::super::super::super::BackendPackedFieldLayout> {
        let pack = self.packs.get(type_name.name.as_str())?;
        let field = pack.fields.iter().find(|field| field.name == field_name)?;
        let primitive = if field.ty.name == "Array" && field.ty.arguments.len() == 2 {
            &field.ty.arguments[0]
        } else {
            &field.ty
        };
        let (scalar_ty, width) = match primitive_type(&primitive.name)? {
            crate::ast::PrimitiveType::Integer { signed, width: width @ 1..=128 } => {
                (super::super::super::super::BackendValueType::Integer { signed, width }, width)
            }
            _ => return None,
        };
        let storage = self.type_layout(pack.storage.type_name(), &mut Vec::new())?;
        Some(super::super::super::super::BackendPackedFieldLayout {
            storage,
            bit_offset: field.offset,
            width,
            big_endian: matches!(pack.endianness, crate::ast::LayoutEndianness::Big),
            scalar_ty,
            ty: field.ty.clone(),
        })
    }

    fn field_for(&self, type_name: &TypeName, field_name: &str) -> Option<BackendFieldLayout> {
        let normalized = self.normalize_type_name(type_name);
        let type_name = &normalized;
        if self.packs.contains_key(type_name.name.as_str()) {
            return self.pack_field_for(type_name, field_name);
        }
        let definition = self.structs.get(type_name.name.as_str())?;
        let packed =
            definition.repr().is_some_and(|repr| repr.is_packed() || repr.is_transparent());
        let substitution = (!definition.generic_parameters.is_empty())
            .then(|| {
                crate::semantic::TypeSubstitution::for_type(
                    &definition.name,
                    &definition.generic_parameters,
                    &type_name.arguments,
                    definition.span,
                )
                .ok()
            })
            .flatten();
        let mut offset = 0u32;
        for field in &definition.fields {
            let field_type = substitution
                .as_ref()
                .map_or_else(|| field.ty.clone(), |substitution| substitution.apply(&field.ty));
            let layout = self.field_storage_layout(&field.role, &field_type)?;
            let field_alignment = if packed { 1 } else { layout.alignment };
            offset = Self::align_up(offset, field_alignment)?;
            if field.name == field_name {
                let declared = matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins);
                return Some(BackendFieldLayout {
                    offset,
                    layout,
                    indirect: declared || field_type.reference_role.is_some(),
                    ty: TypeName { reference_role: None, ..field_type },
                });
            }
            offset = offset.checked_add(layout.size)?;
        }
        None
    }
}

fn builtin_enum_payload_fields(
    layouts: &ProgramLayouts<'_>,
    type_name: &TypeName,
    variant: &str,
) -> Option<Option<Vec<super::super::super::super::BackendEnumPayloadField>>> {
    type_name.language_enum()?;
    let ty = match (variant, type_name.arguments.as_slice()) {
        ("None", _) => return Some(Some(Vec::new())),
        ("Some", [payload]) | ("Ok", [payload, _]) | ("Err", [_, payload]) => payload.clone(),
        _ => return Some(None),
    };
    let layout = layouts.payload_storage_layout(&ty, &mut Vec::new())?;
    Some(Some(vec![super::super::super::super::BackendEnumPayloadField {
        name: "0".to_owned(),
        offset: 0,
        layout,
        ty,
    }]))
}

fn named_enum_payload_fields(
    layouts: &ProgramLayouts<'_>,
    type_name: &TypeName,
    variant: &str,
) -> Option<Vec<super::super::super::super::BackendEnumPayloadField>> {
    let definition = layouts.enums.get(type_name.name.as_str())?;
    let variant = definition.variants.iter().find(|candidate| candidate.name == variant)?;
    let substitution = (!definition.generic_parameters.is_empty())
        .then(|| {
            crate::semantic::TypeSubstitution::for_type(
                &definition.name,
                &definition.generic_parameters,
                &type_name.arguments,
                definition.span,
            )
            .ok()
        })
        .flatten();
    let fields = match &variant.payload {
        EnumPayload::Unit => return Some(Vec::new()),
        EnumPayload::Tuple(types) => types
            .iter()
            .enumerate()
            .map(|(index, ty)| (index.to_string(), ty.clone()))
            .collect::<Vec<_>>(),
        EnumPayload::Struct(fields) => {
            fields.iter().map(|field| (field.name.clone(), field.ty.clone())).collect::<Vec<_>>()
        }
    };
    let mut offset = 0u32;
    let mut result = Vec::new();
    for (name, ty) in fields {
        let ty = substitution
            .as_ref()
            .map_or_else(|| ty.clone(), |substitution| substitution.apply(&ty));
        let layout = layouts.payload_storage_layout(&ty, &mut Vec::new())?;
        offset = ProgramLayouts::align_up(offset, layout.alignment)?;
        result.push(super::super::super::super::BackendEnumPayloadField {
            name,
            offset,
            layout,
            ty,
        });
        offset = offset.checked_add(layout.size)?;
    }
    Some(result)
}

impl ProgramLayouts<'_> {
    fn pack_field_for(&self, type_name: &TypeName, field_name: &str) -> Option<BackendFieldLayout> {
        let pack = self.packs.get(type_name.name.as_str())?;
        if field_name == "storage" {
            let storage = pack.storage.type_name().clone();
            let layout = self.type_layout(&storage, &mut Vec::new())?;
            return Some(BackendFieldLayout { offset: 0, layout, ty: storage, indirect: false });
        }
        let packed = self.packed_field_for(type_name, field_name)?;
        let offset = pack.array_place(field_name)?;
        let layout = self.type_layout(&packed.ty, &mut Vec::new())?;
        Some(BackendFieldLayout { offset, layout, ty: packed.ty, indirect: false })
    }

    /// Whether a value of the type holds a view: it is one, or a part of it at any depth is.
    fn part_is_view(&self, type_name: &TypeName) -> bool {
        let (mut parts, mut seen) = (vec![type_name.clone()], BTreeSet::new());
        while let Some(part) = parts.pop() {
            if part.reference_role.is_some() {
                return true;
            }
            if !seen.insert(part.name.clone()) {
                parts.extend(part.arguments);
                continue;
            }
            if let Some(definition) = self.structs.get(part.name.as_str()) {
                for field in &definition.fields {
                    if matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins) {
                        return true;
                    }
                    parts.push(field.ty.clone());
                }
            } else if let Some(definition) = self.enums.get(part.name.as_str()) {
                for variant in &definition.variants {
                    match &variant.payload {
                        EnumPayload::Unit => {}
                        EnumPayload::Tuple(types) => parts.extend(types.iter().cloned()),
                        EnumPayload::Struct(fields) => {
                            parts.extend(fields.iter().map(|field| field.ty.clone()));
                        }
                    }
                }
            }
            parts.extend(part.arguments);
        }
        false
    }

    /// REQ-CG-0022, BUG-0228: the layout of `Result[T, E]`, a 4-byte
    /// discriminant and the larger payload at its alignment. `visiting` holds
    /// the declarations whose layout is being computed, so a payload that holds
    /// the struct being laid out ends the recursion.
    pub(super) fn result_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<super::super::super::super::abi::BackendEnumLayout> {
        let payloads = type_name.arguments.iter().filter(|argument| !argument.holds_nothing());
        let payload = Self::payload_area(
            payloads.filter_map(|argument| self.payload_storage_layout(argument, visiting)),
        );
        let payload_offset = match payload.as_ref() {
            Some(layout) => Self::align_up(4, layout.alignment)?,
            None => 4,
        };
        let alignment = payload.as_ref().map_or(4, |layout| 4u32.max(layout.alignment));
        Some(super::super::super::super::abi::BackendEnumLayout {
            layout: BackendLayout {
                size: Self::align_up(
                    payload_offset.checked_add(payload.as_ref().map_or(0, |layout| layout.size))?,
                    alignment,
                )?,
                alignment,
            },
            discriminant_offset: 0,
            discriminant_size: 4,
            payload_offset,
            payload,
            niche_pointer: false,
        })
    }
}
