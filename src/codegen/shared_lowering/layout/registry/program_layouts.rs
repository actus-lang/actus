use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use super::*;

/// Program-backed layouts used by the backend-neutral signature contract.
///
/// The provider owns no target backend types. It derives nominal struct layout
/// from the Actus declarations. A view, a runtime handle and a box are one
/// pointer of the target that the program is built for.
/// REQ-CG-0022, REQ-FFI-0001
pub(crate) struct ProgramLayouts<'program> {
    pub(in crate::codegen::shared_lowering::layout) structs:
        BTreeMap<&'program str, &'program StructDef>,
    pub(super) enums: BTreeMap<&'program str, &'program EnumDef>,
    pub(super) packs: BTreeMap<&'program str, &'program PackDecl>,
    declaration_identities: BTreeMap<String, crate::ast::DeclarationId>,
    pub(super) drop_symbols: BTreeMap<String, SymbolIdentity>,
    pointer_bytes: u32,
    /// The layouts of the types that were laid out.
    pub(super) laid_out: RefCell<BTreeMap<TypeName, BackendLayout>>,
    /// The types that were found to hold nothing that a release ends.
    pub(super) without_release: RefCell<BTreeSet<TypeName>>,
}

impl<'program> ProgramLayouts<'program> {
    pub(in crate::codegen::shared_lowering) fn new(
        program: &'program Program,
        namespace: &str,
        package: &str,
        module_path: &str,
        pointer_width: PointerWidth,
    ) -> Self {
        let structs = program
            .declarations
            .iter()
            .filter_map(|declaration| match declaration {
                TopLevelDecl::Struct(definition) => Some((definition.name.as_str(), definition)),
                _ => None,
            })
            .collect();
        let packs = program
            .declarations
            .iter()
            .filter_map(|declaration| match declaration {
                TopLevelDecl::Pack(definition) => Some((definition.name.as_str(), definition)),
                _ => None,
            })
            .collect();
        let enums = program
            .declarations
            .iter()
            .filter_map(|declaration| match declaration {
                TopLevelDecl::Enum(definition) => Some((definition.name.as_str(), definition)),
                _ => None,
            })
            .collect();
        let drops = collect_drop_symbols(program, namespace);
        let declaration_identities =
            crate::modules::DeclarationRegistry::declaration_ids(package, module_path, program);
        let mut layouts = Self {
            structs,
            enums,
            packs,
            declaration_identities,
            drop_symbols: BTreeMap::new(),
            pointer_bytes: u32::from(pointer_width.bytes()),
            laid_out: RefCell::default(),
            without_release: RefCell::default(),
        };
        // A drop contract is keyed like every other lookup of a type, by the type as this
        // program holds it.
        layouts.drop_symbols = drops
            .into_iter()
            .map(|(target, symbol)| (layouts.lookup_key(&target), symbol))
            .collect();
        layouts
    }

    pub(super) fn declaration_type_name(
        &self,
        name: &str,
        span: crate::lexer::SourceSpan,
    ) -> TypeName {
        TypeName::resolved_id(
            self.declaration_identities
                .get(name)
                .copied()
                .unwrap_or_else(|| panic!("missing declaration identity for `{name}`")),
            name.to_owned(),
            Vec::new(),
            None,
            span,
        )
    }

    /// Whether `name` is the spelling of a struct, enum or pack that this program declares.
    fn declares(&self, name: &str) -> bool {
        self.structs.contains_key(name)
            || self.enums.contains_key(name)
            || self.packs.contains_key(name)
    }

    /// REQ-TYPE-0026, REQ-CLEAN-0001: the type as this program holds it, so a drop contract and a release are
    /// found whichever way the type is spelled.
    pub(super) fn normalize_type_name(&self, type_name: &TypeName) -> TypeName {
        // A drop contract, a layout and a release are keyed by the declaration that the program
        // holds under this spelling.
        let resolved = self
            .declares(&type_name.name)
            .then(|| self.declaration_identities.get(&type_name.name).copied())
            .flatten()
            .or(type_name.resolved);
        TypeName {
            name: type_name.name.clone(),
            arguments: type_name
                .arguments
                .iter()
                .map(|argument| self.normalize_type_name(argument))
                .collect(),
            reference_role: type_name.reference_role.clone(),
            span: type_name.span,
            resolved,
        }
    }

    pub(super) fn lookup_key(&self, type_name: &TypeName) -> String {
        self.normalize_type_name(type_name).canonical_lookup_key()
    }

    /// REQ-CG-0022, BUG-0228: a `Result` stored by value in a field, an element
    /// or a payload has a layout only when both of its payloads have one, so a
    /// payload that holds the struct being laid out leaves that struct without
    /// a layout instead of a layout too small for the payload.
    pub(super) fn stored_result_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        for argument in type_name.arguments.iter().filter(|argument| !argument.holds_nothing()) {
            self.payload_storage_layout(argument, visiting)?;
        }
        self.result_layout(type_name, visiting).map(|layout| layout.layout)
    }

    pub(super) fn struct_layout(
        &self,
        name: &str,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        if visiting.iter().any(|candidate| candidate == name) {
            return None;
        }
        let definition = self.structs.get(name)?;
        if definition.repr().is_some_and(|repr| repr.is_transparent()) {
            let field = definition.fields.first()?;
            let layout = self.field_storage_layout(&field.role, &field.ty)?;
            return (definition.fields.len() == 1).then_some(layout);
        }
        let packed = definition.repr().is_some_and(|repr| repr.is_packed());
        let explicit_alignment = definition.repr().and_then(|repr| repr.alignment()).unwrap_or(1);
        visiting.push(name.to_owned());
        let mut size = 0u32;
        let mut alignment = 1u32;
        for field in &definition.fields {
            let field_layout = match field.role {
                StructFieldRole::Abs | StructFieldRole::Ins => self.view_layout(&field.ty),
                StructFieldRole::Erg | StructFieldRole::Value => {
                    self.type_layout(&field.ty, visiting)?
                }
            };
            let field_alignment = if packed { 1 } else { field_layout.alignment };
            size = Self::align_up(size, field_alignment)?;
            size = size.checked_add(field_layout.size)?;
            alignment = alignment.max(field_alignment);
        }
        visiting.pop();
        alignment = alignment.max(explicit_alignment);
        Some(BackendLayout { size: Self::align_up(size, alignment)?, alignment })
    }

    pub(super) fn array_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        let [element, capacity] = type_name.arguments.as_slice() else {
            return None;
        };
        let capacity = capacity.name.parse::<u32>().ok()?;
        let element = self.payload_storage_layout(element, visiting)?;
        let size = element.size.checked_mul(capacity)?;
        Some(BackendLayout {
            size: Self::align_up(size, element.alignment)?,
            alignment: element.alignment,
        })
    }

    pub(super) fn named_enum_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<super::super::super::super::abi::BackendEnumLayout> {
        let key = type_name.canonical_key();
        if visiting.iter().any(|candidate| candidate == &key) {
            return None;
        }
        let definition = self.enums.get(type_name.name.as_str())?;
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
        visiting.push(key);
        let payload = self.largest_enum_payload(definition, substitution.as_ref(), visiting);
        visiting.pop();
        let payload_offset = match payload {
            Some(layout) => Self::align_up(4, layout.alignment)?,
            None => 4,
        };
        let alignment = payload.map_or(4, |layout| 4u32.max(layout.alignment));
        let size = Self::align_up(
            payload_offset.checked_add(payload.map_or(0, |layout| layout.size))?,
            alignment,
        )?;
        Some(super::super::super::super::abi::BackendEnumLayout {
            layout: BackendLayout { size, alignment },
            discriminant_offset: 0,
            discriminant_size: 4,
            payload_offset,
            payload,
            niche_pointer: false,
        })
    }

    fn largest_enum_payload(
        &self,
        definition: &EnumDef,
        substitution: Option<&crate::semantic::TypeSubstitution>,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        let variants = definition.variants.iter();
        Self::payload_area(variants.filter_map(|variant| {
            self.enum_variant_payload_layout(variant, substitution, visiting)
        }))
    }

    /// The bytes that hold the payload of any one variant, as a union of C has them: as many as
    /// the largest payload takes, at an alignment that suits every payload. `None` for an enum
    /// that stores no payload.
    /// GitHub issue #276.
    /// REQ-CG-0032
    pub(super) fn payload_area(
        payloads: impl Iterator<Item = BackendLayout>,
    ) -> Option<BackendLayout> {
        let area = payloads.reduce(|area, payload| BackendLayout {
            size: area.size.max(payload.size),
            alignment: area.alignment.max(payload.alignment),
        })?;
        Some(BackendLayout { size: Self::align_up(area.size, area.alignment)?, ..area })
    }

    fn enum_variant_payload_layout(
        &self,
        variant: &crate::ast::EnumVariant,
        substitution: Option<&crate::semantic::TypeSubstitution>,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        let types = match &variant.payload {
            EnumPayload::Unit => return None,
            EnumPayload::Tuple(types) => types
                .iter()
                .map(|ty| substitution.map_or_else(|| ty.clone(), |s| s.apply(ty)))
                .collect::<Vec<_>>(),
            EnumPayload::Struct(fields) => fields
                .iter()
                .map(|field| substitution.map_or_else(|| field.ty.clone(), |s| s.apply(&field.ty)))
                .collect::<Vec<_>>(),
        };
        self.sequence_layout(&types, visiting)
    }

    fn sequence_layout(
        &self,
        types: &[TypeName],
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        let mut size = 0u32;
        let mut alignment = 1u32;
        for type_name in types {
            let field = self.payload_storage_layout(type_name, visiting)?;
            size = Self::align_up(size, field.alignment)?;
            size = size.checked_add(field.size)?;
            alignment = alignment.max(field.alignment);
        }
        Some(BackendLayout { size: Self::align_up(size, alignment)?, alignment })
    }

    /// The storage of an enum payload or of an array element of type `type_name`: a view, or any
    /// other value by itself.
    /// REQ-VIEW-0018, REQ-CG-0088
    pub(super) fn payload_storage_layout(
        &self,
        type_name: &TypeName,
        visiting: &mut Vec<String>,
    ) -> Option<BackendLayout> {
        if matches!(type_name.reference_role, Some(Role::Abs | Role::Ins)) {
            Some(self.view_layout(type_name))
        } else {
            self.type_layout(type_name, visiting)
        }
    }

    /// The storage of a view of a value of type `viewed`: the address of the
    /// viewed value, whatever its size; for a `Buffer` the header of the view,
    /// which belongs to the participant that holds it; for an enum without
    /// payloads its tag.
    /// REQ-VIEW-0018, REQ-CG-0045, REQ-CG-0069
    fn view_layout(&self, viewed: &TypeName) -> BackendLayout {
        if self.is_tag(viewed) {
            return Self::scalar_layout(4);
        }
        let word = self.pointer_layout();
        match viewed.is_language_type("Buffer") {
            true => BackendLayout { size: word.size * 3, alignment: word.alignment },
            false => word,
        }
    }

    /// The layout of a runtime handle, such as a box: one pointer.
    pub(in crate::codegen::shared_lowering) fn handle_layout(&self) -> BackendLayout {
        self.pointer_layout()
    }

    pub(super) fn pointer_layout(&self) -> BackendLayout {
        Self::scalar_layout(self.pointer_bytes)
    }

    pub(super) fn scalar_layout(size: u32) -> BackendLayout {
        BackendLayout { size, alignment: size.max(1) }
    }

    pub(super) fn integer_layout(width: u8) -> Option<BackendLayout> {
        let size = match width {
            1..=8 => 1,
            9..=16 => 2,
            17..=32 => 4,
            33..=64 => 8,
            65..=128 => 16,
            _ => return None,
        };
        Some(Self::scalar_layout(size))
    }

    pub(in crate::codegen::shared_lowering::layout) fn align_up(
        value: u32,
        alignment: u32,
    ) -> Option<u32> {
        if alignment == 0 || !alignment.is_power_of_two() {
            return None;
        }
        value.checked_add(alignment - 1).map(|rounded| rounded & !(alignment - 1))
    }

    /// The storage of a field of role `role` and type `type_name`: a view when the field is
    /// declared so or when the type that its instance is given is one, and the value otherwise.
    /// REQ-VIEW-0124
    pub(in crate::codegen::shared_lowering::layout) fn field_storage_layout(
        &self,
        role: &StructFieldRole,
        type_name: &TypeName,
    ) -> Option<BackendLayout> {
        match role {
            StructFieldRole::Abs | StructFieldRole::Ins => Some(self.view_layout(type_name)),
            _ => self.payload_storage_layout(type_name, &mut Vec::new()),
        }
    }

    pub(super) fn cleanup_field(
        &self,
        root_type: &TypeName,
        path: &str,
    ) -> Option<(TypeName, BackendCleanupField)> {
        let mut current_name = root_type.name.clone();
        let mut offset = 0u32;
        let mut segments = path.split('.').filter(|segment| !segment.is_empty()).peekable();
        while let Some(segment) = segments.next() {
            let definition = self.structs.get(current_name.as_str())?;
            let mut field_offset = 0u32;
            let mut selected = None;
            for field in &definition.fields {
                let layout = self.field_storage_layout(&field.role, &field.ty)?;
                field_offset = Self::align_up(field_offset, layout.alignment)?;
                if field.name == segment {
                    selected = Some((field, layout));
                    break;
                }
                field_offset = field_offset.checked_add(layout.size)?;
            }
            let (field, layout) = selected?;
            let absolute_offset = offset.checked_add(field_offset)?;
            if segments.peek().is_none() {
                return Some((
                    field.ty.clone(),
                    BackendCleanupField {
                        offset: absolute_offset,
                        size: layout.size,
                        alignment: layout.alignment,
                    },
                ));
            }
            if matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins) {
                return None;
            }
            current_name = field.ty.name.clone();
            offset = absolute_offset;
        }
        None
    }

    pub(super) fn cleanup_descriptor(
        &self,
        bridge: BackendCleanupBridge,
        layout: BackendLayout,
        field: Option<BackendCleanupField>,
    ) -> BackendCleanupResolvedDescriptor {
        BackendCleanupResolvedDescriptor {
            descriptor: BackendCleanupBridgeDescriptor {
                bridge,
                argument: if field.is_some() {
                    BackendCleanupArgument::FieldAddress
                } else if matches!(
                    bridge,
                    BackendCleanupBridge::BufferDrop
                        | BackendCleanupBridge::AggregateDrop { .. }
                        | BackendCleanupBridge::BoxedDrop { .. }
                        | BackendCleanupBridge::SecureZero { .. }
                ) {
                    BackendCleanupArgument::Value
                } else {
                    BackendCleanupArgument::Address
                },
                result: if bridge == BackendCleanupBridge::RegionDrop {
                    BackendCleanupResult::Status
                } else {
                    BackendCleanupResult::Ignored
                },
            },
            layout,
            field,
            performance_symbol: None,
        }
    }
}
