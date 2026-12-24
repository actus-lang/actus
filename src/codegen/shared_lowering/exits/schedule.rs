//! The exits of the verb bodies of a program, resolved from the exit lists of the semantic model.

use crate::ast::TypeName;
use crate::codegen::BackendContractError;
use crate::codegen::model::LoweredCleanupInstruction;
use crate::lexer::SourceSpan;
use crate::semantic::{
    CleanupAction, HeldBox, LoopExitKind, PlaceReplacement, ReplacedPlace, ScopeCleanup,
    SemanticModel, TemporaryRelease,
};

use super::super::layout::ProgramLayouts;
use super::releases::{
    ArenaRelease, BoxConstruction, CleanupStep, OwnerRelease, PlaceRelease, ScopeRelease,
};

/// What the lowering of a verb body needs to release owners: the cleanup
/// plans recorded on each function as metadata, and the exit lists resolved
/// into the steps that run.
pub(crate) type CleanupInputs<'a> = (&'a [crate::codegen::BackendCleanupPlan], &'a CleanupSchedule);

/// Every exit of one verb body with what it releases. A scope end releases
/// one scope; a `return` and a `break` or `continue` release the scopes they
/// leave, innermost first.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct VerbExits {
    scope_ends: Vec<ScopeRelease>,
    returns: Vec<(SourceSpan, Vec<ScopeRelease>)>,
    loops: Vec<(SourceSpan, LoopExitKind, Vec<ScopeRelease>)>,
    drops: Vec<(SourceSpan, OwnerRelease)>,
    replacements: Vec<(SourceSpan, OwnerRelease)>,
    revivals: Vec<SourceSpan>,
    places: Vec<(SourceSpan, PlaceRelease)>,
    temporaries: Vec<(SourceSpan, SourceSpan, PlaceRelease)>,
    read_parts: Vec<SourceSpan>,
    boxes: Vec<(SourceSpan, BoxConstruction)>,
    lent_contents: Vec<SourceSpan>,
    viewed_contents: Vec<SourceSpan>,
    observing_bindings: Vec<SourceSpan>,
    copied_views: Vec<SourceSpan>,
    held_boxes: Vec<HeldBox>,
}

impl VerbExits {
    /// What the end of the scope at `span` releases on its fallthrough path.
    pub(crate) fn scope_end(&self, span: SourceSpan) -> Option<&ScopeRelease> {
        self.scope_ends.iter().find(|scope| scope.span == span)
    }

    /// What the `return` (or `?` failure exit) at `span` releases.
    pub(crate) fn return_exit(&self, span: SourceSpan) -> Option<&[ScopeRelease]> {
        self.returns.iter().find(|(at, _)| *at == span).map(|(_, scopes)| scopes.as_slice())
    }

    /// What the `break` or `continue` at `span` releases.
    pub(crate) fn loop_exit(
        &self,
        span: SourceSpan,
        kind: &LoopExitKind,
    ) -> Option<&[ScopeRelease]> {
        let exit = self.loops.iter().find(|(at, exit, _)| *at == span && exit == kind);
        exit.map(|(_, _, scopes)| scopes.as_slice())
    }

    /// What the explicit `drop` at `span` releases.
    pub(crate) fn explicit_drop(&self, span: SourceSpan) -> Option<&OwnerRelease> {
        self.drops.iter().find(|(at, _)| *at == span).map(|(_, owner)| owner)
    }

    /// What the assignment at `span` releases before it stores a new value.
    pub(crate) fn replacement(&self, span: SourceSpan) -> Option<&OwnerRelease> {
        self.replacements.iter().find(|(at, _)| *at == span).map(|(_, owner)| owner)
    }

    /// Whether the assignment at `span` gives a value to an owner whose value
    /// was moved or dropped before it (REQ-CG-0024).
    pub(crate) fn revives(&self, span: SourceSpan) -> bool {
        self.revivals.contains(&span)
    }

    /// What the assignment to a field or an element at `span` releases
    /// before it stores the new value.
    pub(crate) fn place_replacement(&self, span: SourceSpan) -> Option<&PlaceRelease> {
        self.places.iter().find(|(at, _)| *at == span).map(|(_, place)| place)
    }

    /// What the call of `box` at `span` builds.
    pub(crate) fn box_call(&self, span: SourceSpan) -> Option<&BoxConstruction> {
        self.boxes.iter().find(|(at, _)| *at == span).map(|(_, construction)| construction)
    }

    /// Whether the argument at `span` lends the contents of a box (REQ-STD-0020).
    pub(crate) fn lends_contents(&self, span: SourceSpan) -> bool {
        self.lent_contents.contains(&span)
    }

    /// Whether the place at `span` is a box that a view observes as its contents (REQ-STD-0020).
    pub(crate) fn views_contents(&self, span: SourceSpan) -> bool {
        self.viewed_contents.contains(&span)
    }

    /// Whether the binding declared at `span` observes a place of another owner (REQ-CG-0043).
    pub(crate) fn observes(&self, span: SourceSpan) -> bool {
        self.observing_bindings.contains(&span)
    }

    /// Whether the view at `span` gives an `abs` binding a copy of what it observes.
    pub(crate) fn copies_view(&self, span: SourceSpan) -> bool {
        self.copied_views.contains(&span)
    }

    /// The type of the box that the `abs` binding declared at `span` holds and observes the
    /// contents of (REQ-CLEAN-0082).
    pub(crate) fn held_box(&self, span: SourceSpan) -> Option<&TypeName> {
        self.held_boxes.iter().find(|held| held.span == span).map(|held| &held.type_name)
    }

    /// The release of the temporary produced by the expression at `span`.
    pub(crate) fn temporary(&self, span: SourceSpan) -> Option<&PlaceRelease> {
        self.temporaries.iter().find(|(at, _, _)| *at == span).map(|(_, _, release)| release)
    }

    /// Whether the expression at `span` reads a part of a temporary that ends after the read
    /// (REQ-CLEAN-0090).
    pub(crate) fn reads_temporary(&self, span: SourceSpan) -> bool {
        self.read_parts.contains(&span)
    }

    /// The temporaries released once the expression at `span` is evaluated,
    /// each with the span of the expression that produced it.
    pub(crate) fn temporaries_released_after(
        &self,
        span: SourceSpan,
    ) -> Vec<(SourceSpan, &PlaceRelease)> {
        self.temporaries
            .iter()
            .filter(|(_, after, _)| *after == span)
            .map(|(at, _, release)| (*at, release))
            .collect()
    }
}

/// The exits of every verb body of a program, by the body's name and span.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct CleanupSchedule {
    verbs: Vec<(String, SourceSpan, VerbExits)>,
}

impl CleanupSchedule {
    /// Resolves every exit list of `model` with the layouts of the program.
    pub(crate) fn build(
        model: &SemanticModel,
        layouts: &ProgramLayouts<'_>,
    ) -> Result<Self, BackendContractError> {
        let resolver = Resolver { model, layouts };
        let mut verbs = Vec::with_capacity(model.verb_cleanups.len());
        for record in &model.verb_cleanups {
            let exits = VerbExits {
                scope_ends: model.cleanup_plans[record.scopes.clone()]
                    .iter()
                    .map(|scope| resolver.scope(scope))
                    .collect::<Result<_, _>>()?,
                returns: model.return_unwind_plans[record.returns.clone()]
                    .iter()
                    .map(|plan| Ok((plan.span, resolver.scopes(&plan.scopes)?)))
                    .collect::<Result<_, BackendContractError>>()?,
                loops: model.loop_unwind_plans[record.loops.clone()]
                    .iter()
                    .map(|plan| Ok((plan.span, plan.kind.clone(), resolver.scopes(&plan.scopes)?)))
                    .collect::<Result<_, BackendContractError>>()?,
                drops: resolver.drops(&model.explicit_drops[record.drops.clone()])?,
                replacements: resolver
                    .drops(&model.replacement_drops[record.replacements.clone()])?,
                revivals: model.reviving_assignments[record.revivals.clone()].to_vec(),
                places: resolver.places(&model.place_replacements[record.places.clone()])?,
                temporaries: resolver
                    .temporaries(&model.temporary_releases[record.temporaries.clone()])?,
                read_parts: read_parts(&model.temporary_releases[record.temporaries.clone()]),
                boxes: resolver.boxes(&model.box_calls[record.boxes.clone()])?,
                lent_contents: model.lent_contents[record.lent.clone()].to_vec(),
                viewed_contents: model.viewed_contents[record.viewed.clone()].to_vec(),
                observing_bindings: model.observing_bindings[record.observing.clone()].to_vec(),
                copied_views: model.copied_views[record.copied.clone()].to_vec(),
                held_boxes: model.held_boxes[record.held.clone()].to_vec(),
            };
            verbs.push((record.name.clone(), record.span, exits));
        }
        Ok(Self { verbs })
    }

    /// The exits of the verb body `name` declared at `span`.
    pub(crate) fn verb(&self, name: &str, span: SourceSpan) -> Option<&VerbExits> {
        let verb = self.verbs.iter().find(|(found, at, _)| found == name && *at == span);
        verb.map(|(_, _, exits)| exits)
    }
}

/// The name under which the lowering keeps the box that the `abs` binding `name` holds, beside
/// the view of its contents. No program can write it.
pub(crate) fn held_box_name(name: &str) -> String {
    format!("box held by {name}")
}

/// The reads of a part of one of the `temporaries`.
fn read_parts(temporaries: &[TemporaryRelease]) -> Vec<SourceSpan> {
    let reads = temporaries.iter().filter(|temporary| temporary.span != temporary.release_after);
    reads.map(|temporary| temporary.release_after).collect()
}

struct Resolver<'a, 'program> {
    model: &'a SemanticModel,
    layouts: &'a ProgramLayouts<'program>,
}

impl Resolver<'_, '_> {
    fn scopes(&self, scopes: &[ScopeCleanup]) -> Result<Vec<ScopeRelease>, BackendContractError> {
        scopes.iter().map(|scope| self.scope(scope)).collect()
    }

    fn scope(&self, scope: &ScopeCleanup) -> Result<ScopeRelease, BackendContractError> {
        let mut owners = Vec::new();
        let mut arenas = Vec::new();
        for action in &scope.actions {
            if let CleanupAction::ResetArena { binding_index } = action {
                arenas.extend(self.arena(*binding_index)?);
            } else if let Some(owner) = self.action(action)? {
                owners.push(owner);
            }
        }
        Ok(ScopeRelease { span: scope.span, owners, arenas })
    }

    /// The release of the arena owner `binding_index`, from the capacity its
    /// type names and the pointer width of the target; `None` when the type
    /// names no concrete capacity.
    fn arena(&self, binding_index: usize) -> Result<Option<ArenaRelease>, BackendContractError> {
        let Some(type_name) = self.model.binding_type_names.get(&binding_index) else {
            return Ok(None);
        };
        let Some(capacity) =
            type_name.arguments.first().and_then(|capacity| capacity.name.parse::<u32>().ok())
        else {
            return Ok(None);
        };
        let Some(layout) =
            crate::codegen::BackendLayoutProvider::layout_for(self.layouts, type_name)
        else {
            return Ok(None);
        };
        let name = self.name(binding_index)?;
        Ok(Some(ArenaRelease { name, capacity, width: layout.size }))
    }

    fn drops(
        &self,
        drops: &[crate::semantic::ExplicitDrop],
    ) -> Result<Vec<(SourceSpan, OwnerRelease)>, BackendContractError> {
        let mut releases = Vec::new();
        for drop in drops {
            let action = if drop.moved_fields.is_empty() {
                CleanupAction::DropBinding { binding_index: drop.binding_index }
            } else {
                CleanupAction::DropRemainingFields {
                    binding_index: drop.binding_index,
                    moved_fields: drop.moved_fields.clone(),
                }
            };
            if let Some(owner) = self.action(&action)? {
                releases.push((drop.span, owner));
            }
        }
        Ok(releases)
    }

    fn places(
        &self,
        places: &[PlaceReplacement],
    ) -> Result<Vec<(SourceSpan, PlaceRelease)>, BackendContractError> {
        let mut releases = Vec::new();
        for place in places {
            let steps = match &place.place {
                ReplacedPlace::Field { owner_type, field, moved_fields } => {
                    self.layouts.field_release_steps(owner_type, field, moved_fields)?
                }
                ReplacedPlace::Element { element_type } => {
                    self.layouts.release_steps(Some(element_type), None, &[])?
                }
            };
            if !steps.is_empty() {
                let binding_index = place.binding_index;
                let name = self.name(binding_index)?;
                let action = LoweredCleanupInstruction::DropBinding { binding_index, name };
                releases.push((place.span, PlaceRelease { action, steps }));
            }
        }
        Ok(releases)
    }

    /// The release of each temporary, addressed from the value of the
    /// expression that produced it. A temporary belongs to no binding, so its
    /// action names none (`usize::MAX`); the action only tells the back ends
    /// that a value is released.
    fn temporaries(
        &self,
        temporaries: &[TemporaryRelease],
    ) -> Result<Vec<(SourceSpan, SourceSpan, PlaceRelease)>, BackendContractError> {
        let mut releases = Vec::new();
        for temporary in temporaries {
            let taken = temporary.taken.as_slice();
            let steps = self.layouts.release_steps(Some(&temporary.type_name), None, taken)?;
            if steps.is_empty() && taken.is_empty() {
                continue;
            }
            let action = LoweredCleanupInstruction::DropBinding {
                binding_index: usize::MAX,
                name: "temporary".to_owned(),
            };
            let release = PlaceRelease { action, steps };
            releases.push((temporary.span, temporary.release_after, release));
        }
        Ok(releases)
    }

    fn boxes(
        &self,
        calls: &[crate::semantic::BoxCall],
    ) -> Result<Vec<(SourceSpan, BoxConstruction)>, BackendContractError> {
        calls
            .iter()
            .map(|call| {
                let owners = self.temporaries(&call.owners)?;
                let owners = owners.into_iter().map(|(span, _, release)| (span, release));
                let contents = call.contents.clone();
                Ok((call.span, BoxConstruction { contents, owners: owners.collect() }))
            })
            .collect()
    }

    /// The release of one action, or `None` when it releases nothing at run
    /// time: a view ends, and an owner of a plain data type owns no resource.
    /// An arena is released by `arena`.
    fn action(&self, action: &CleanupAction) -> Result<Option<OwnerRelease>, BackendContractError> {
        let (binding_index, steps, action) = match action {
            CleanupAction::EndBorrow { .. } | CleanupAction::ResetArena { .. } => return Ok(None),
            CleanupAction::ReleaseHeldValue { binding_index } => {
                let steps = self.owner_steps(*binding_index, &[])?;
                let action = LoweredCleanupInstruction::ReleaseHeldValue {
                    binding_index: *binding_index,
                    name: self.name(*binding_index)?,
                };
                (*binding_index, steps, action)
            }
            CleanupAction::DropBinding { binding_index } => {
                let steps = self.owner_steps(*binding_index, &[])?;
                let action = LoweredCleanupInstruction::DropBinding {
                    binding_index: *binding_index,
                    name: self.name(*binding_index)?,
                };
                (*binding_index, steps, action)
            }
            CleanupAction::DropRemainingFields { binding_index, moved_fields } => {
                let steps = self.owner_steps(*binding_index, moved_fields)?;
                let action = LoweredCleanupInstruction::DropBindingFields {
                    binding_index: *binding_index,
                    name: self.name(*binding_index)?,
                    moved_fields: moved_fields.clone(),
                };
                (*binding_index, steps, action)
            }
            CleanupAction::DropPayloadField { binding_index, enum_name, variant, field } => {
                let steps = match self.model.binding_type_names.get(binding_index) {
                    Some(type_name) => {
                        self.layouts.payload_release_steps(type_name, variant, field)?
                    }
                    None => Vec::new(),
                };
                let action = LoweredCleanupInstruction::DropPayloadField {
                    binding_index: *binding_index,
                    name: self.name(*binding_index)?,
                    enum_name: enum_name.clone(),
                    variant: variant.clone(),
                    field: field.clone(),
                };
                (*binding_index, steps, action)
            }
        };
        if steps.is_empty() {
            return Ok(None);
        }
        let mut name = self.name(binding_index)?;
        if self.model.holds_box(binding_index) {
            name = held_box_name(&name);
        }
        Ok(Some(OwnerRelease { binding_index, name, action, steps }))
    }

    fn owner_steps(
        &self,
        binding_index: usize,
        moved_fields: &[String],
    ) -> Result<Vec<CleanupStep>, BackendContractError> {
        let binding = self.model.bindings.get(binding_index).ok_or_else(|| {
            BackendContractError::InvalidCleanupContract(format!(
                "cleanup references invalid binding `{binding_index}`"
            ))
        })?;
        self.layouts.release_steps(
            self.model.released_type(binding_index),
            binding.ty,
            moved_fields,
        )
    }

    fn name(&self, binding_index: usize) -> Result<String, BackendContractError> {
        self.model.bindings.get(binding_index).map(|binding| binding.name.clone()).ok_or_else(
            || {
                BackendContractError::InvalidCleanupContract(format!(
                    "cleanup references invalid binding `{binding_index}`"
                ))
            },
        )
    }
}
