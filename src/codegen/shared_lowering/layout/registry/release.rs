//! The cleanup of one value as a list of bridge calls (ADR-0125).
//!
//! A value is released by, in this order, its own drop contract, the release
//! of each field it still owns in reverse declaration order (recursively),
//! and the storage that holds it. An enum releases the payload of its active
//! variant only: every payload step carries a guard on the variant tag the
//! value holds. An array releases its elements, last element first: one step
//! repeats the release of an element. Each step
//! addresses its part of the value by an offset from the owner's root, so a
//! step never needs a value of its own. A box releases its contents and then
//! frees its block (ADR-0147): the steps of the contents are relative to the
//! block, which a step reaches through the box's pointer.
//!
//! The parts are followed to the end. They are finite, because analysis rejects
//! a declaration that holds itself in place or through a box (REQ-TYPE-0003).

use super::super::super::errors::unsupported;
use super::*;
use crate::codegen::shared_lowering::exits::{CleanupGuard, CleanupHop, CleanupStep, StepRelease};
use crate::codegen::{BackendEnumLayout, BackendEnumPayloadField};
use crate::lexer::SourceSpan;

/// Where the parts of one owner are collected: the owner's layout, which every
/// field step is relative to, and the steps found so far.
struct ReleaseWalk {
    root_layout: BackendLayout,
    steps: Vec<CleanupStep>,
}

impl ProgramLayouts<'_> {
    /// The steps that release the value of an owner of `type_name` (or of the
    /// builtin `builtin`), except the field paths in `moved_fields`, which
    /// were moved out before the release (ADR-0046). A partially moved owner
    /// does not run its own drop contract, because it no longer holds a whole
    /// value, but its storage is still released.
    pub(in crate::codegen::shared_lowering) fn release_steps(
        &self,
        type_name: Option<&TypeName>,
        builtin: Option<BuiltinType>,
        moved_fields: &[String],
    ) -> Result<Vec<CleanupStep>, BackendContractError> {
        let root = type_name.map(|type_name| self.normalize_type_name(type_name));
        if builtin == Some(BuiltinType::Buffer)
            || root.as_ref().is_some_and(|root| root.name == "Buffer")
        {
            return Ok(vec![unguarded(self.resource_cleanup(BackendCleanupBridge::BufferDrop))]);
        }
        let Some(root) =
            root.filter(|root| !matches!(root.reference_role, Some(Role::Abs | Role::Ins)))
        else {
            if type_name.is_none() && builtin.is_none() {
                let reason = "internal compiler error: an owner that is released has no type";
                return Err(unsupported(SourceSpan::new(0, 0), reason));
            }
            return Ok(Vec::new());
        };
        if root.name == "Region" {
            return Ok(vec![unguarded(self.resource_cleanup(BackendCleanupBridge::RegionDrop))]);
        }
        if let Some(contents) = root.boxed_contents() {
            // The value of a box is the address of its block.
            return validated(self.box_release_steps(contents, &[], (moved_fields, ""))?);
        }
        if root.names_type_parameter() {
            return Ok(Vec::new());
        }
        let root_layout = self.known_layout(&root)?;
        let mut walk = ReleaseWalk { root_layout, steps: Vec::new() };
        self.collect_release(&mut walk, &root, 0, &[], (moved_fields, ""))?;
        walk.steps.extend(self.release_storage(&root, root_layout));
        validated(walk.steps)
    }

    /// The steps that release the field `field` of a value of `owner_type`,
    /// addressed from that value, except the paths in `moved_fields`
    /// (relative to the field), which were moved out before; a field with a
    /// moved part does not run its own drop contract. An assignment to the
    /// field runs them before it stores the new value (ADR-0125).
    pub(in crate::codegen::shared_lowering) fn field_release_steps(
        &self,
        owner_type: &TypeName,
        field: &str,
        moved_fields: &[String],
    ) -> Result<Vec<CleanupStep>, BackendContractError> {
        let owner_type = self.normalize_type_name(owner_type);
        if owner_type.names_type_parameter() {
            return Ok(Vec::new());
        }
        let root_layout = self.known_layout(&owner_type)?;
        let slot = self.field_for(&owner_type, field);
        let slot = slot.ok_or_else(|| unknown(&owner_type, &format!("a field `{field}`")))?;
        let mut walk = ReleaseWalk { root_layout, steps: Vec::new() };
        self.collect_release(&mut walk, &slot.ty, slot.offset, &[], (moved_fields, ""))?;
        validated(walk.steps)
    }

    /// The steps that release the payload field `field` of the variant
    /// `variant` of an enum of `enum_type`, which a `case dat` branch took
    /// over without binding the field. The variant `_` releases the whole
    /// value by its active variant (a wildcard branch).
    pub(in crate::codegen::shared_lowering) fn payload_release_steps(
        &self,
        enum_type: &TypeName,
        variant: &str,
        field: &str,
    ) -> Result<Vec<CleanupStep>, BackendContractError> {
        if variant == "_" {
            return self.release_steps(Some(enum_type), None, &[]);
        }
        let enum_type = self.normalize_type_name(enum_type);
        if enum_type.names_type_parameter() {
            return Ok(Vec::new());
        }
        let layout = self.known_enum_layout(&enum_type)?;
        let fields = self.known_payload(&enum_type, variant)?;
        let mut walk = ReleaseWalk { root_layout: layout.layout, steps: Vec::new() };
        for payload in fields.iter().filter(|payload| payload.name == field) {
            let offset = layout.payload_offset + payload.offset;
            self.collect_release(&mut walk, &payload.ty, offset, &[], (&[], ""))?;
        }
        validated(walk.steps)
    }

    /// The steps that release a box of `contents` whose block `path` leads to:
    /// everything the contents still own, the zeroing of a `zero_on_drop`
    /// value, and the block itself. `moved` is as in `collect_release`: the
    /// paths moved out of a box are the paths inside its contents.
    /// REQ-STD-0018: the contents end before the block is freed. REQ-STD-0023: a partly moved
    /// box releases the rest of its contents and its block.
    fn box_release_steps(
        &self,
        contents: &TypeName,
        path: &[CleanupHop],
        moved: (&[String], &str),
    ) -> Result<Vec<CleanupStep>, BackendContractError> {
        let contents = self.normalize_type_name(contents);
        if contents.names_type_parameter() {
            // The body of a generic verb, which only its specializations lower.
            return Ok(Vec::new());
        }
        let layout = self.known_layout(&contents)?;
        let mut walk = ReleaseWalk { root_layout: layout, steps: Vec::new() };
        self.collect_release(&mut walk, &contents, 0, path, moved)?;
        let free =
            BackendCleanupBridge::BoxedDrop { size: layout.size, alignment: layout.alignment };
        let storage = self.secret_storage(&contents, layout).into_iter().chain([free]);
        walk.steps.extend(storage.map(|bridge| CleanupStep {
            release: StepRelease::Bridge(self.cleanup_descriptor(bridge, layout, None)),
            path: path.to_vec(),
        }));
        Ok(walk.steps)
    }

    /// Adds the steps that release the value of `type_name` stored at
    /// `offset` in the owner. A type whose whole value needs none is remembered
    /// and not followed again. `path` is the way to this part of the owner and
    /// the variant tests every step of it needs; `moved` holds the moved paths and the path of this
    /// part inside the owner.
    fn collect_release(
        &self,
        walk: &mut ReleaseWalk,
        type_name: &TypeName,
        offset: u32,
        path: &[CleanupHop],
        moved: (&[String], &str),
    ) -> Result<(), BackendContractError> {
        let type_name = self.normalize_type_name(type_name);
        if matches!(type_name.reference_role, Some(Role::Abs | Role::Ins))
            || self.without_release.borrow().contains(&type_name)
        {
            return Ok(());
        }
        let collected = walk.steps.len();
        self.collect_owned_release(walk, &type_name, offset, path, moved)?;
        if walk.steps.len() == collected && moved.0.is_empty() {
            self.without_release.borrow_mut().insert(type_name);
        }
        Ok(())
    }

    /// The steps of `collect_release` for a value that is not a view.
    fn collect_owned_release(
        &self,
        walk: &mut ReleaseWalk,
        type_name: &TypeName,
        offset: u32,
        path: &[CleanupHop],
        moved: (&[String], &str),
    ) -> Result<(), BackendContractError> {
        match type_name.name.as_str() {
            "Buffer" | "Region" => {
                let bridge = if type_name.name == "Buffer" {
                    BackendCleanupBridge::BufferDrop
                } else {
                    BackendCleanupBridge::RegionDrop
                };
                let field = self.field_slot(offset, self.pointer_layout());
                let descriptor = self.cleanup_descriptor(bridge, walk.root_layout, Some(field));
                let release = StepRelease::Bridge(descriptor);
                walk.steps.push(CleanupStep { release, path: path.to_vec() });
            }
            "Array" => self.collect_array_release(walk, type_name, offset, path)?,
            _ if let Some(contents) = type_name.boxed_contents() => {
                let mut path = path.to_vec();
                let pointer = self.pointer_layout();
                path.push(CleanupHop::Block { owner: walk.root_layout, offset, pointer });
                walk.steps.extend(self.box_release_steps(contents, &path, moved)?);
            }
            _ if self.enum_layout_for(type_name).is_some()
                && (self.enums.contains_key(type_name.name.as_str())
                    || type_name.language_enum().is_some()) =>
            {
                self.collect_enum_release(walk, type_name, offset, path)?;
            }
            _ if self.structs.contains_key(type_name.name.as_str()) => {
                self.collect_struct_release(walk, type_name, offset, path, moved)?;
            }
            _ => self.push_drop_contract(walk, type_name, offset, path)?,
        }
        Ok(())
    }

    /// Releases the elements of a fixed array, the last element first.
    /// REQ-CLEAN-0033: an array releases its elements, last element first.
    fn collect_array_release(
        &self,
        walk: &mut ReleaseWalk,
        type_name: &TypeName,
        offset: u32,
        path: &[CleanupHop],
    ) -> Result<(), BackendContractError> {
        let [element, capacity] = type_name.arguments.as_slice() else {
            return Err(unknown(type_name, "an element type and a capacity"));
        };
        let capacity = capacity.name.parse::<u32>();
        let count = capacity.map_err(|_| unknown(type_name, "a number of elements"))?;
        let layout = self.known_layout(element)?;
        // An element that owns nothing ends without a step, whatever the capacity.
        let mut one = ReleaseWalk { root_layout: layout, steps: Vec::new() };
        self.collect_release(&mut one, element, 0, &[], (&[], ""))?;
        if one.steps.is_empty() || count == 0 {
            return Ok(());
        }
        let release = StepRelease::Elements { offset, count, element: layout, steps: one.steps };
        walk.steps.push(CleanupStep { release, path: path.to_vec() });
        Ok(())
    }

    /// Releases an enum: its own drop contract, then the payload of every
    /// variant, each guarded by that variant's tag, so only the active
    /// variant's payload is released.
    /// REQ-CLEAN-0032: an enum releases the payload of its active variant.
    fn collect_enum_release(
        &self,
        walk: &mut ReleaseWalk,
        type_name: &TypeName,
        offset: u32,
        path: &[CleanupHop],
    ) -> Result<(), BackendContractError> {
        let layout = self.known_enum_layout(type_name)?;
        if layout.niche_pointer {
            return Ok(());
        }
        self.push_drop_contract(walk, type_name, offset, path)?;
        for (variant, discriminant) in self.enum_variants(type_name)? {
            let fields = self.known_payload(type_name, &variant)?;
            let guard = CleanupGuard {
                owner: walk.root_layout,
                offset: offset + layout.discriminant_offset,
                size: layout.discriminant_size,
                discriminant,
            };
            let mut path = path.to_vec();
            path.push(CleanupHop::Variant(guard));
            for field in fields.iter().rev() {
                let field_offset = offset + layout.payload_offset + field.offset;
                self.collect_release(walk, &field.ty, field_offset, &path, (&[], ""))?;
            }
        }
        Ok(())
    }

    /// Every variant of an enum with the tag that selects it.
    fn enum_variants(
        &self,
        type_name: &TypeName,
    ) -> Result<Vec<(String, u32)>, BackendContractError> {
        if let Some(language_enum) = type_name.language_enum() {
            let variants = language_variants(language_enum);
            return Ok(variants.map(|(variant, tag)| (variant.to_owned(), tag)).to_vec());
        }
        let definition = self.enums.get(type_name.name.as_str());
        let definition = definition.ok_or_else(|| unknown(type_name, "variants"))?;
        let names = definition.variants.iter().map(|variant| variant.name.clone());
        Ok(names.zip(0..).collect())
    }

    /// Releases a struct: its own drop contract unless a part of it was moved
    /// out, then every field it still owns in reverse declaration order. A
    /// view field (`abs` or `ins`) owns nothing.
    /// REQ-CLEAN-0027: a struct runs its own drop contract, then releases its owned fields in
    /// reverse declaration order.
    /// REQ-CLEAN-0018, REQ-CLEAN-0054: the struct releases the fields it owns, after its own drop
    /// contract. REQ-CLEAN-0019: a moved field is skipped. REQ-CLEAN-0020: a view field owns
    /// nothing.
    fn collect_struct_release(
        &self,
        walk: &mut ReleaseWalk,
        type_name: &TypeName,
        offset: u32,
        path: &[CleanupHop],
        (moved, part): (&[String], &str),
    ) -> Result<(), BackendContractError> {
        let definition = self.structs.get(type_name.name.as_str());
        let definition = definition.ok_or_else(|| unknown(type_name, "fields"))?;
        let inside = |candidate: &String| {
            part.is_empty() || candidate == part || candidate.starts_with(&format!("{part}."))
        };
        if !moved.iter().any(inside) {
            self.push_drop_contract(walk, type_name, offset, path)?;
        }
        for field in definition.fields.iter().rev() {
            if matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins) {
                continue;
            }
            let field_path =
                if part.is_empty() { field.name.clone() } else { format!("{part}.{}", field.name) };
            if moved.contains(&field_path) {
                continue;
            }
            let slot = self.field_for(type_name, &field.name);
            let slot =
                slot.ok_or_else(|| unknown(type_name, &format!("a field `{}`", field.name)))?;
            let field_offset = offset + slot.offset;
            self.collect_release(walk, &slot.ty, field_offset, path, (moved, &field_path))?;
        }
        Ok(())
    }

    /// Adds a call of the `Drop` performance of `type_name`, when it has one,
    /// on the part of the owner at `offset`.
    fn push_drop_contract(
        &self,
        walk: &mut ReleaseWalk,
        type_name: &TypeName,
        offset: u32,
        path: &[CleanupHop],
    ) -> Result<(), BackendContractError> {
        let Some(symbol) = self.drop_symbols.get(&self.lookup_key(type_name)) else {
            return Ok(());
        };
        let layout = self.known_layout(type_name)?;
        let (argument, field) = if offset == 0 && layout == walk.root_layout {
            (BackendCleanupArgument::Address, None)
        } else {
            (BackendCleanupArgument::FieldAddress, Some(self.field_slot(offset, layout)))
        };
        let descriptor = BackendCleanupResolvedDescriptor {
            descriptor: BackendCleanupBridgeDescriptor {
                bridge: BackendCleanupBridge::PerformanceDrop,
                argument,
                result: BackendCleanupResult::Ignored,
            },
            layout: walk.root_layout,
            field,
            performance_symbol: Some(symbol.clone()),
        };
        let release = StepRelease::Bridge(descriptor);
        walk.steps.push(CleanupStep { release, path: path.to_vec() });
        Ok(())
    }

    /// The release of the storage of a whole owner, after its parts: a secret
    /// is zeroed and a large aggregate's heap block is freed.
    /// REQ-CLEAN-0078, REQ-CLEAN-0080: the storage of a `zero_on_drop` owner is zeroed after its parts
    /// when the owner is cleaned up.
    fn release_storage(&self, root: &TypeName, layout: BackendLayout) -> Option<CleanupStep> {
        if let Some(bridge) = self.secret_storage(root, layout) {
            return Some(unguarded(self.cleanup_descriptor(bridge, layout, None)));
        }
        if layout.size < crate::codegen::LARGE_AGGREGATE_THRESHOLD {
            return None;
        }
        let bridge =
            BackendCleanupBridge::AggregateDrop { size: layout.size, alignment: layout.alignment };
        Some(unguarded(self.cleanup_descriptor(bridge, layout, None)))
    }

    /// The zeroing of the storage of a `zero_on_drop` value.
    fn secret_storage(
        &self,
        type_name: &TypeName,
        layout: BackendLayout,
    ) -> Option<BackendCleanupBridge> {
        self.structs
            .get(type_name.name.as_str())
            .is_some_and(|definition| definition.is_zero_on_drop())
            .then_some(BackendCleanupBridge::SecureZero { size: layout.size })
    }

    /// The layout of a value of `type_name`: a `Result`, which has no layout
    /// of its own in the type table, takes the layout of its enum. A type
    /// without one would end without a release, so it stops the build.
    fn known_layout(&self, type_name: &TypeName) -> Result<BackendLayout, BackendContractError> {
        self.type_layout(type_name, &mut Vec::new())
            .or_else(|| self.enum_layout_for(type_name).map(|layout| layout.layout))
            .ok_or_else(|| unknown(type_name, "a neutral layout"))
    }

    fn known_enum_layout(
        &self,
        type_name: &TypeName,
    ) -> Result<BackendEnumLayout, BackendContractError> {
        self.enum_layout_for(type_name).ok_or_else(|| unknown(type_name, "an enum layout"))
    }

    fn known_payload(
        &self,
        type_name: &TypeName,
        variant: &str,
    ) -> Result<Vec<BackendEnumPayloadField>, BackendContractError> {
        self.enum_variant_payload_fields(type_name, variant)
            .ok_or_else(|| unknown(type_name, &format!("a payload of the variant `{variant}`")))
    }

    fn field_slot(&self, offset: u32, layout: BackendLayout) -> BackendCleanupField {
        BackendCleanupField { offset, size: layout.size, alignment: layout.alignment }
    }
}

/// The internal error for a type whose release asks for `part`, which it does
/// not have: a release that left it out would leak.
fn unknown(type_name: &TypeName, part: &str) -> BackendContractError {
    let reason = format!("internal compiler error: the release of `{type_name}` needs {part}");
    unsupported(type_name.span, reason)
}

fn unguarded(descriptor: BackendCleanupResolvedDescriptor) -> CleanupStep {
    CleanupStep { release: StepRelease::Bridge(descriptor), path: Vec::new() }
}

fn validated(steps: Vec<CleanupStep>) -> Result<Vec<CleanupStep>, BackendContractError> {
    steps.iter().try_for_each(validate_step)?;
    Ok(steps)
}

fn validate_step(step: &CleanupStep) -> Result<(), BackendContractError> {
    match &step.release {
        StepRelease::Bridge(descriptor) => descriptor.validate(),
        StepRelease::Elements { steps, .. } => steps.iter().try_for_each(validate_step),
    }
}
