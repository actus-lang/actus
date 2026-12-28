use crate::ast::{BindingOrigin, Role, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, ScopeFrame};
use super::errors::{SemanticError, SemanticErrorKind};
use super::model::{Binding, SemanticModel};
use super::state::OwnershipState;

/// One step of an exit list (ADR-0125). Every action names its binding by
/// binding index, never by name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CleanupAction {
    EndBorrow {
        borrow_id: usize,
    },
    /// Releases the payload field `field` of `variant` of the enum owner
    /// `binding_index`, which a `case dat` branch consumed without binding the
    /// field. The variant `_` and an empty field release the whole subject by
    /// its active variant (a wildcard branch of `case dat`).
    DropPayloadField {
        binding_index: usize,
        enum_name: String,
        variant: String,
        field: String,
    },
    /// Releases the whole value of a live owner.
    DropBinding {
        binding_index: usize,
    },
    /// Releases what a partially moved owner still owns at this exit: every
    /// owned field except the paths in `moved_fields` (ADR-0046). The owner has no
    /// drop contract of its own: one that has is whole here (REQ-CLEAN-0107).
    DropRemainingFields {
        binding_index: usize,
        moved_fields: Vec<String>,
    },
    ResetArena {
        binding_index: usize,
    },
    /// Releases the fresh owner that the `abs` binding `binding_index` holds and nothing else
    /// owns (ADR-0146 [B8], BUG-0202). The binding stays a view and is never dropped; the owner
    /// it observes is a temporary of the binding's scope. The binding's whole value is that
    /// owner on every path (an `if` or `case` that makes it on some paths only is rejected,
    /// BUG-0207), so the release is unconditional like every other step (REQ-CLEAN-0024).
    ReleaseHeldValue {
        binding_index: usize,
    },
}

/// Where the exit lists of one analysed verb body lie in the model (ADR-0125).
/// The plans of a body are recorded while it is analysed, so each list of the
/// model holds them as one contiguous range. A body is identified by its name
/// and its source span: a specialised generic verb has a name of its own and
/// every other verb or performance method a span of its own. Code generation
/// looks an exit up only inside the ranges of the body it lowers, so equal
/// spans in two instances of one generic verb never meet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerbCleanup {
    pub name: String,
    pub span: SourceSpan,
    /// Scope ends, in `SemanticModel::cleanup_plans`.
    pub scopes: std::ops::Range<usize>,
    /// `return` statements and `?` failure exits, in `return_unwind_plans`.
    pub returns: std::ops::Range<usize>,
    /// `break` and `continue` statements, in `loop_unwind_plans`.
    pub loops: std::ops::Range<usize>,
    /// Explicit `drop(x)` statements, in `explicit_drops`.
    pub drops: std::ops::Range<usize>,
    /// Assignments that release the value an owner held, in `replacement_drops`.
    pub replacements: std::ops::Range<usize>,
    /// Assignments to an owner that held no value, in `reviving_assignments`.
    pub revivals: std::ops::Range<usize>,
    /// Assignments to a field or an element that release the value the place
    /// held, in `place_replacements`.
    pub places: std::ops::Range<usize>,
    /// Temporaries that no binding receives, in `temporary_releases`.
    pub temporaries: std::ops::Range<usize>,
    /// Calls of `box`, in `box_calls`.
    pub boxes: std::ops::Range<usize>,
    /// Arguments that lend the contents of a box, in `lent_contents`.
    pub lent: std::ops::Range<usize>,
    /// The places of boxes that are viewed as their contents, in `viewed_contents`.
    pub viewed: std::ops::Range<usize>,
    /// The `abs` bindings that observe a place, in `observing_bindings`.
    pub observing: std::ops::Range<usize>,
    /// The views whose value an `abs` binding keeps, in `copied_views`.
    pub copied: std::ops::Range<usize>,
    /// The boxes that an `abs` binding holds, in `held_boxes`.
    pub held: std::ops::Range<usize>,
}

/// The box that the `abs` binding `binding_index`, declared at `span`, holds because no other
/// participant does: the binding observes the contents, and its scope releases the box.
/// REQ-CLEAN-0082, REQ-STD-0020
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HeldBox {
    pub binding_index: usize,
    pub span: SourceSpan,
    pub type_name: TypeName,
}

impl SemanticModel {
    /// The type of the value that the release of the binding `binding_index` ends: the box that
    /// it holds, or the value of the type of the binding.
    pub(crate) fn released_type(&self, binding_index: usize) -> Option<&TypeName> {
        let held = self.held_boxes.iter().find(|held| held.binding_index == binding_index);
        held.map(|held| &held.type_name).or_else(|| self.binding_type_names.get(&binding_index))
    }

    /// Whether the binding `binding_index` holds a box and observes its contents.
    pub(crate) fn holds_box(&self, binding_index: usize) -> bool {
        self.held_boxes.iter().any(|held| held.binding_index == binding_index)
    }
}

/// A value that an expression produces and no binding receives (ADR-0125,
/// bug #128): the result of a call whose value a statement discards
/// (`make();`), or the call a field or an element is read from
/// (`pair().a.id`). It is released once the expression at `release_after`
/// has been evaluated: the call itself for a discarded value, the outermost
/// read of the path otherwise.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemporaryRelease {
    pub span: SourceSpan,
    pub release_after: SourceSpan,
    pub type_name: TypeName,
    /// The path of the field that the expression at `release_after` takes out
    /// of the value, which is released without it (REQ-CLEAN-0090).
    pub taken: Option<String>,
}

/// A call of `box` at `span` that builds a value of the type `contents` in a
/// block of its own (REQ-STD-0019). `owners` are released, in this order, when
/// no block could be allocated (REQ-STD-0022): the owners handed over for the
/// parts of the value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoxCall {
    pub span: SourceSpan,
    pub contents: TypeName,
    pub owners: Vec<TemporaryRelease>,
}

/// The place whose value an assignment releases before it stores the new one
/// (ADR-0125).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReplacedPlace {
    /// The field `field` of a value of `owner_type`, the type of the
    /// expression the field is read from (`c` in `c.b = ...`, `c.inner` in
    /// `c.inner.b = ...`). `moved_fields` are the paths inside the field,
    /// relative to it, that were moved out before the assignment: they are
    /// not released, and neither is the field's own drop contract, because
    /// the field no longer holds a whole value (ADR-0046).
    Field { owner_type: TypeName, field: String, moved_fields: Vec<String> },
    /// An element of an array whose elements are of `element_type`. An
    /// element is always owned: a value cannot be moved out of an element.
    Element { element_type: TypeName },
}

/// An assignment at `span` to a place inside the binding `binding_index` (an
/// owner or an `ins` loan) that releases the value the place held, after the
/// assigned expression was evaluated and before the new value is stored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlaceReplacement {
    pub span: SourceSpan,
    pub binding_index: usize,
    pub place: ReplacedPlace,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScopeCleanup {
    pub depth: usize,
    pub span: SourceSpan,
    pub actions: Vec<CleanupAction>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnwindPlan {
    pub span: SourceSpan,
    pub scopes: Vec<ScopeCleanup>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LoopExitKind {
    Break,
    Continue,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoopUnwindPlan {
    pub span: SourceSpan,
    pub kind: LoopExitKind,
    pub scopes: Vec<ScopeCleanup>,
}

/// The releases of the owners of `frame`, last declared first: each live owner, and in the
/// place of an `abs` binding the fresh owner it holds (REQ-CLEAN-0082).
fn owner_releases(
    frame: &ScopeFrame,
    live_owners: &[usize],
    bindings: &[Binding],
) -> Vec<CleanupAction> {
    let mut actions = Vec::new();
    for index in frame.declaration_indices.iter().rev() {
        if live_owners.contains(index) {
            actions.push(match &bindings[*index].ownership {
                OwnershipState::PartiallyMoved { fields } => CleanupAction::DropRemainingFields {
                    binding_index: *index,
                    moved_fields: fields.clone(),
                },
                _ => CleanupAction::DropBinding { binding_index: *index },
            });
        } else if frame.held_values.contains(index) {
            actions.push(CleanupAction::ReleaseHeldValue { binding_index: *index });
        }
    }
    actions
}

impl Analyzer {
    /// REQ-CLEAN-0002: one release for each live owner of the exit.
    /// REQ-CLEAN-0005: the owners of the scope are dropped where it ends. REQ-CLEAN-0006: last declared
    /// first. REQ-CLEAN-0011, REQ-CLEAN-0012: views, loans and moved owners are left out.
    /// REQ-CLEAN-0013: a partly moved owner drops its remaining fields.
    /// REQ-CLEAN-0026: the owners are the `erg` bindings and the `erg` and `dat` parameters.
    /// REQ-CLEAN-0019: a partly moved owner drops only the fields it still owns.
    /// REQ-CLEAN-0056, REQ-CLEAN-0066: each live owner is released exactly once. REQ-CLEAN-0058: an `abs`
    /// view never receives a drop. REQ-CLEAN-0060: a moved or dropped owner is left out. REQ-CLEAN-0067:
    /// an arena owner is emptied in one step.
    /// REQ-CLEAN-0061, REQ-CLEAN-0063: a view only ends its borrow; its owner is dropped once.
    /// REQ-CLEAN-0053: a scalar binding is a value and is never released, so the plan lists no action
    /// for it; tools and back ends see only real releases.
    /// REQ-CLEAN-0082: the fresh owner an `abs` binding holds is released where an owner declared
    /// in the binding's place would be, once, at every exit of its scope.
    /// REQ-CLEAN-0107: an owner with a drop contract is whole at the exit, whose place is `exit`;
    /// `None` is the end of a scope that no path reaches, where no owner ends.
    pub(super) fn plan_scope_cleanup(
        &self,
        (depth, exit): (usize, Option<SourceSpan>),
        frame: &ScopeFrame,
    ) -> Result<ScopeCleanup, SemanticError> {
        let mut actions = frame
            .borrow_ids
            .iter()
            .rev()
            .map(|borrow_id| CleanupAction::EndBorrow { borrow_id: *borrow_id })
            .collect::<Vec<_>>();
        actions.extend(frame.payload_cleanup.iter().rev().map(
            |(binding_index, enum_name, variant, field)| CleanupAction::DropPayloadField {
                binding_index: *binding_index,
                enum_name: enum_name.clone(),
                variant: variant.clone(),
                field: field.clone(),
            },
        ));
        // Only the live owner of a resource is cleaned up, exactly once (ADR-0027).
        // A moved or dropped owner and an `abs` or `ins` view hand the resource to
        // someone else, so neither a drop nor an arena reset is planned for them.
        // The state is the one at this exit (ADR-0125): a partially moved owner
        // releases the fields it still owns here, whatever happens to it later.
        let live_owners = frame
            .declaration_indices
            .iter()
            .rev()
            .copied()
            .filter(|index| self.is_live_owner(*index))
            .collect::<Vec<_>>();
        if let Some(exit) = exit {
            for owner in &live_owners {
                self.ensure_binding_ends_whole(*owner, exit)?;
            }
        }
        actions.extend(owner_releases(frame, &live_owners, &self.model.bindings));
        actions.extend(
            live_owners
                .iter()
                .filter(|index| {
                    self.binding_type_names
                        .get(*index)
                        .is_some_and(|type_name| type_name.name == "Arena")
                })
                .map(|index| CleanupAction::ResetArena { binding_index: *index }),
        );
        Ok(ScopeCleanup { depth, span: frame.span, actions })
    }

    /// REQ-CLEAN-0011, REQ-CLEAN-0012, REQ-CLEAN-0053: an owner that still holds a resource at this
    /// exit: an active or partly moved `erg` or `dat` binding that is not a scalar.
    /// REQ-CG-0071: what was read of a compared place is a value, and the place still owns its own.
    fn is_live_owner(&self, index: usize) -> bool {
        let binding = &self.model.bindings[index];
        !self.binding_is_scalar(index)
            && binding.origin != BindingOrigin::Read
            && matches!(binding.role, Role::Erg | Role::Dat)
            && matches!(
                binding.ownership,
                OwnershipState::Active | OwnershipState::PartiallyMoved { .. }
            )
    }

    /// Opens the record of the exit lists of the verb body `name` at `span` (REQ-CLEAN-0015).
    pub(super) fn begin_verb_cleanup(&mut self, name: &str, span: SourceSpan) {
        let model = &self.model;
        let record = VerbCleanup {
            name: name.to_owned(),
            span,
            scopes: model.cleanup_plans.len()..model.cleanup_plans.len(),
            returns: model.return_unwind_plans.len()..model.return_unwind_plans.len(),
            loops: model.loop_unwind_plans.len()..model.loop_unwind_plans.len(),
            drops: model.explicit_drops.len()..model.explicit_drops.len(),
            replacements: model.replacement_drops.len()..model.replacement_drops.len(),
            revivals: model.reviving_assignments.len()..model.reviving_assignments.len(),
            places: model.place_replacements.len()..model.place_replacements.len(),
            temporaries: model.temporary_releases.len()..model.temporary_releases.len(),
            boxes: model.box_calls.len()..model.box_calls.len(),
            lent: model.lent_contents.len()..model.lent_contents.len(),
            viewed: model.viewed_contents.len()..model.viewed_contents.len(),
            observing: model.observing_bindings.len()..model.observing_bindings.len(),
            copied: model.copied_views.len()..model.copied_views.len(),
            held: model.held_boxes.len()..model.held_boxes.len(),
        };
        self.model.verb_cleanups.push(record);
    }

    /// Closes the record opened by `begin_verb_cleanup` after the body was
    /// analysed, so that it covers every exit list the body produced.
    pub(super) fn end_verb_cleanup(&mut self) {
        let temporaries = self.model.temporary_releases.len();
        let revivals = self.model.reviving_assignments.len();
        let (scopes, returns, loops, drops, replacements, places) = (
            self.model.cleanup_plans.len(),
            self.model.return_unwind_plans.len(),
            self.model.loop_unwind_plans.len(),
            self.model.explicit_drops.len(),
            self.model.replacement_drops.len(),
            self.model.place_replacements.len(),
        );
        if let Some(record) = self.model.verb_cleanups.last_mut() {
            record.scopes.end = scopes;
            record.returns.end = returns;
            record.loops.end = loops;
            record.drops.end = drops;
            record.replacements.end = replacements;
            record.places.end = places;
            record.temporaries.end = temporaries;
            record.revivals.end = revivals;
            record.boxes.end = self.model.box_calls.len();
            record.lent.end = self.model.lent_contents.len();
            record.viewed.end = self.model.viewed_contents.len();
            record.observing.end = self.model.observing_bindings.len();
            record.copied.end = self.model.copied_views.len();
            record.held.end = self.model.held_boxes.len();
        }
    }

    /// REQ-CLEAN-0022, REQ-CLEAN-0023: the exit list of a `return` or a `?` releases the live
    /// owners of every scope being left, innermost first.
    /// REQ-CLEAN-0059, REQ-CLEAN-0065: a returned owner is left out; the plan is the one of a scope end.
    pub(super) fn plan_return_unwind(&mut self, span: SourceSpan) -> Result<(), SemanticError> {
        let plans = self
            .scopes
            .iter()
            .enumerate()
            .rev()
            .map(|(index, frame)| self.plan_scope_cleanup((index + 1, Some(span)), frame))
            .collect::<Result<_, _>>()?;
        self.model.return_unwind_plans.push(UnwindPlan { span, scopes: plans });
        Ok(())
    }

    /// REQ-CLEAN-0022: the exit list of a `break` or a `continue` releases the live owners of the
    /// scopes it leaves.
    /// REQ-CLEAN-0065: the plan of `break` and `continue` is the one of a scope end. REQ-CLEAN-0070: the
    /// target is the nearest enclosing loop, also from a `case` arm. REQ-CLEAN-0071: a `for` loop uses it.
    pub(super) fn plan_loop_unwind(
        &mut self,
        kind: LoopExitKind,
        keyword: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(&boundary) = self.loop_boundaries.last() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::LoopControlOutsideLoop { keyword: keyword.to_owned() },
                span,
            });
        };
        let plans = self.scopes[boundary..]
            .iter()
            .enumerate()
            .rev()
            .map(|(offset, frame)| {
                self.plan_scope_cleanup((boundary + offset + 1, Some(span)), frame)
            })
            .collect::<Result<_, _>>()?;
        self.model.loop_unwind_plans.push(LoopUnwindPlan { span, kind, scopes: plans });
        Ok(())
    }
}
