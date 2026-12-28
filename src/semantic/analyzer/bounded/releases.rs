//! REQ-EFF-0013: the owners that end in a body, where each ends and the whole values that end with
//! it, from the exit lists of the body (ADR-0125).

use crate::ast::{StructFieldRole, TypeName};
use crate::lexer::SourceSpan;

use super::Analyzer;
use crate::semantic::cleanup::{ScopeCleanup, TemporaryRelease, VerbCleanup};
use crate::semantic::program_facts::{Release, ReleaseEnd};
use crate::semantic::{CleanupAction, ExplicitDrop, ReplacedPlace, TypeSubstitution};

/// The scope and the binding that an owner ends with, and the values that end by each exit.
type EndWithScope = ((SourceSpan, usize), Vec<Vec<TypeName>>);

impl Analyzer {
    /// The owners released by the exit lists, the explicit drops, the replaced
    /// values, the temporaries and the calls of `box` of the body `name` at `span`.
    pub(super) fn releases_of(&self, name: &str, span: SourceSpan) -> Vec<Release> {
        let model = &self.model;
        let record = model.verb_cleanups.iter().find(|r| r.name == name && r.span == span);
        let record = record.expect("a body that was judged has the record of its cleanup");
        let mut releases = self.releases_at_exits(record);
        let dropped = model.explicit_drops[record.drops.clone()].iter();
        let replaced = model.replacement_drops[record.replacements.clone()].iter();
        releases.extend(dropped.chain(replaced).map(|drop| self.release_by_action(drop)));
        for place in &model.place_replacements[record.places.clone()] {
            let (type_name, moved) = self.replaced_type(&place.place);
            releases.push(self.release_of_value(type_name, moved, place.span));
        }
        let boxes = model.box_calls[record.boxes.clone()].iter();
        let temporaries = &model.temporary_releases[record.temporaries.clone()];
        for TemporaryRelease { type_name, taken, span, .. } in
            temporaries.iter().chain(boxes.flat_map(|call| &call.owners))
        {
            releases.push(self.release_of_value(type_name.clone(), taken.as_slice(), *span));
        }
        releases
    }

    /// The owners that end with a scope: where it closes, or where a `return`, a `?`, a `break` or a
    /// `continue` leaves it. Each is one release with every exit that can run it, because an owner
    /// ends once however many ways lead out of its scope.
    fn releases_at_exits(&self, record: &VerbCleanup) -> Vec<Release> {
        let model = &self.model;
        let closed = model.cleanup_plans[record.scopes.clone()].iter();
        let returns = model.return_unwind_plans[record.returns.clone()].iter();
        let loops = model.loop_unwind_plans[record.loops.clone()].iter();
        let left = returns.flat_map(|plan| &plan.scopes).chain(loops.flat_map(|plan| &plan.scopes));
        let mut ends: Vec<EndWithScope> = Vec::new();
        for ScopeCleanup { span, actions, .. } in closed.chain(left) {
            let mut exit: Vec<(usize, Vec<TypeName>)> = Vec::new();
            for (index, ended) in actions.iter().filter_map(|action| self.ended_by(action)) {
                match exit.iter_mut().find(|(owner, _)| *owner == index) {
                    Some((_, values)) => values.extend(ended),
                    None => exit.push((index, ended)),
                }
            }
            for (index, values) in exit {
                match ends.iter_mut().find(|(owner, _)| *owner == (*span, index)) {
                    Some((_, exits)) if exits.contains(&values) => {}
                    Some((_, exits)) => exits.push(values),
                    None => ends.push(((*span, index), vec![values])),
                }
            }
        }
        let releases = ends.into_iter().map(|((scope, index), exits)| {
            self.release_of_binding(index, ReleaseEnd::Scope(scope), exits)
        });
        releases.collect()
    }

    /// The binding whose value `action` ends, and the whole values that end with it.
    fn ended_by(&self, action: &CleanupAction) -> Option<(usize, Vec<TypeName>)> {
        Some(match action {
            CleanupAction::DropBinding { binding_index }
            | CleanupAction::ReleaseHeldValue { binding_index } => {
                (*binding_index, vec![self.bound_type(*binding_index)])
            }
            CleanupAction::DropRemainingFields { binding_index, moved_fields } => {
                (*binding_index, self.whole_parts(self.bound_type(*binding_index), moved_fields))
            }
            CleanupAction::DropPayloadField { binding_index, variant, field, .. } => {
                let subject = self.bound_type(*binding_index);
                let ended = if variant == "_" {
                    // An arm that names no variant ends the whole subject.
                    subject
                } else {
                    let slots = self.payload_fields(&subject, variant).into_iter();
                    let slot = slots.into_iter().find(|(name, _)| name == field);
                    slot.expect("a payload that is released has a slot of its variant").1
                };
                (*binding_index, vec![ended])
            }
            CleanupAction::ResetArena { .. } | CleanupAction::EndBorrow { .. } => return None,
        })
    }

    /// The type of the value that the binding `index` holds.
    fn bound_type(&self, index: usize) -> TypeName {
        self.model
            .held_boxes
            .iter()
            .find(|held| held.binding_index == index)
            .map(|held| &held.type_name)
            .or_else(|| self.binding_type_names.get(&index))
            .expect("an owner that ends has a type")
            .clone()
    }

    fn release_of_binding(
        &self,
        index: usize,
        end: ReleaseEnd,
        exits: Vec<Vec<TypeName>>,
    ) -> Release {
        let binding = &self.model.bindings[index];
        let name = (!self.binding_is_generated(index)).then(|| binding.name.clone());
        Release { type_name: self.bound_type(index), span: binding.span, binding: name, end, exits }
    }

    /// The release that a `drop` or an assignment to a whole owner makes.
    fn release_by_action(&self, drop: &ExplicitDrop) -> Release {
        let ended = self.whole_parts(self.bound_type(drop.binding_index), &drop.moved_fields);
        self.release_of_binding(drop.binding_index, ReleaseEnd::Action(drop.span), vec![ended])
    }

    /// The release of a value of `type_name` that no binding holds, by the action at `span`.
    fn release_of_value(&self, type_name: TypeName, moved: &[String], span: SourceSpan) -> Release {
        let exits = vec![self.whole_parts(type_name.clone(), moved)];
        Release { type_name, span, binding: None, end: ReleaseEnd::Action(span), exits }
    }

    /// The type of the value that an assignment to a field or an element releases, and the parts
    /// that left it before.
    fn replaced_type<'p>(&self, place: &'p ReplacedPlace) -> (TypeName, &'p [String]) {
        match place {
            ReplacedPlace::Field { owner_type, field, moved_fields } => {
                let fields = self.held_fields(owner_type);
                let field = fields.into_iter().find(|(name, _)| name == field);
                let (_, held) = field.expect("an assignment that was accepted names a field");
                (held, moved_fields)
            }
            ReplacedPlace::Element { element_type } => (element_type.clone(), &[]),
        }
    }

    /// The whole values that a value of `type_name` still holds when the paths `moved` left it: the
    /// value itself when none did, and otherwise each field that is whole, or what a field still
    /// holds. The paths out of a box are paths of its contents.
    /// REQ-CLEAN-0019
    fn whole_parts(&self, type_name: TypeName, moved: &[String]) -> Vec<TypeName> {
        if moved.is_empty() {
            return vec![type_name];
        }
        if let Some(contents) = type_name.boxed_contents() {
            return self.whole_parts(contents.clone(), moved);
        }
        let stays = |(field, _): &(String, TypeName)| !moved.contains(field);
        let fields = self.held_fields(&type_name).into_iter().filter(stays);
        let parts = fields.flat_map(|(field, held)| {
            let inside =
                moved.iter().filter_map(|path| path.strip_prefix(&field)?.strip_prefix('.'));
            self.whole_parts(held, &inside.map(str::to_owned).collect::<Vec<_>>())
        });
        parts.collect()
    }

    /// The fields that a value of the struct type `type_name` owns, with the types that they have
    /// in it, which can name the type parameters of the verb that owns the value.
    fn held_fields(&self, type_name: &TypeName) -> Vec<(String, TypeName)> {
        let definition = self.struct_types.get(&type_name.name);
        let definition = definition.expect("a value with a field is a struct of the unit");
        let given = TypeSubstitution::for_type(
            &type_name.name,
            &definition.generic_parameters,
            &type_name.arguments,
            type_name.span,
        );
        let given =
            given.expect("a type that was accepted gives every type parameter its argument");
        let owned = definition
            .fields
            .iter()
            .filter(|field| matches!(field.role, StructFieldRole::Value | StructFieldRole::Erg));
        owned.map(|field| (field.name.clone(), given.apply(&field.ty))).collect()
    }
}
