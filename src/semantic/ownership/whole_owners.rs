//! An owner with a drop contract is whole where it ends (REQ-CLEAN-0107 in ADR-0027): the contract
//! takes the whole value as `ins self`, so a part that was taken out is put back before.

use crate::ast::{Pattern, PatternBinding, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::enums::payload_slots::sub_patterns;
use crate::semantic::errors::{EndedOwner, EndedWithoutPart, SemanticError, SemanticErrorKind};
use crate::semantic::state::OwnershipState;

/// A value with a drop contract that a part left.
struct TakenApart {
    /// The path of the value inside the owner that ends; empty for the owner itself.
    path: String,
    type_name: TypeName,
    /// The path of the part inside the value.
    part: String,
}

impl Analyzer {
    /// Rejects the end of the binding `index` at `span` when a part left it, or left a value in it,
    /// that has a drop contract.
    /// REQ-CLEAN-0107
    pub(in crate::semantic) fn ensure_binding_ends_whole(
        &self,
        index: usize,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let OwnershipState::PartiallyMoved { fields } = &self.model.bindings[index].ownership
        else {
            return Ok(());
        };
        let Some(type_name) = self.binding_type_names.get(&index) else { return Ok(()) };
        self.ensure_place_ends_whole(&self.written_name(index), type_name, fields, span)
    }

    /// [`Analyzer::ensure_binding_ends_whole`] for the value of the type `type_name` in the place
    /// `place`, which the parts at the paths `moved` left.
    /// REQ-CLEAN-0107
    pub(in crate::semantic) fn ensure_place_ends_whole(
        &self,
        place: &str,
        type_name: &TypeName,
        moved: &[String],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let moved = moved.iter().map(String::as_str).collect::<Vec<_>>();
        let Some(apart) = self.taken_apart(type_name, &moved) else { return Ok(()) };
        let place = match apart.path.as_str() {
            "" => place.to_owned(),
            path => format!("{place}.{path}"),
        };
        Err(ended_without_part(EndedOwner::Place(place), &apart, span))
    }

    /// Rejects a new value that no participant holds and that ends in the body which was judged
    /// without a part, when the part left a value that has a drop contract.
    /// REQ-CLEAN-0107, REQ-CLEAN-0090
    pub(in crate::semantic) fn ensure_unheld_values_end_whole(&self) -> Result<(), SemanticError> {
        let first = self.model.verb_cleanups.last().map_or(0, |record| record.temporaries.start);
        for released in &self.model.temporary_releases[first..] {
            let taken = released.taken.as_deref().unwrap_or_default();
            if let Some(apart) = self.taken_apart(&released.type_name, &[taken]) {
                return Err(ended_without_part(EndedOwner::Unheld, &apart, released.release_after));
            }
        }
        Ok(())
    }

    /// Rejects the arm of a `case dat` whose pattern takes a participant out of the payload of the
    /// owner `name`, whose type `type_name` has a drop contract: a payload cannot be put back. A
    /// scalar is a value and is read, and a view was never a part of the owner.
    /// REQ-CLEAN-0107
    pub(in crate::semantic) fn ensure_arm_keeps_whole(
        &self,
        name: &str,
        type_name: &TypeName,
        pattern: &Pattern,
    ) -> Result<(), SemanticError> {
        let Pattern::Variant { payload, .. } = pattern else { return Ok(()) };
        let is_taken = |binding: &&PatternBinding| {
            let held = self.pattern_binding_type(pattern, &binding.name, Some(type_name));
            binding.name != "_"
                && held.is_some_and(|ty| ty.reference_role.is_none() && !self.type_is_scalar(&ty))
        };
        let bindings = sub_patterns(payload).into_iter().map(|written| written.binding);
        match bindings.into_iter().find(is_taken) {
            Some(taken) => {
                let (type_name, part) = (type_name.clone(), taken.name.clone());
                let apart = TakenApart { path: String::new(), type_name, part };
                Err(ended_without_part(EndedOwner::Subject(name.to_owned()), &apart, taken.span))
            }
            None => Ok(()),
        }
    }

    /// The first value in a value of the type `type_name`, itself included, that has a drop contract
    /// and that one of the parts at the paths `moved` left. The contents of a box are the value.
    fn taken_apart(&self, type_name: &TypeName, moved: &[&str]) -> Option<TakenApart> {
        let part = (*moved.first()?).to_owned();
        if part.is_empty() {
            return None;
        }
        if self.has_drop_contract(type_name) {
            return Some(TakenApart { path: String::new(), type_name: type_name.clone(), part });
        }
        if let Some(contents) = type_name.boxed_contents() {
            return self.taken_apart(contents, moved);
        }
        let definition = self.struct_types.get(&type_name.name)?;
        let (name, parameters) = (&type_name.name, &definition.generic_parameters);
        let types =
            TypeSubstitution::for_type(name, parameters, &type_name.arguments, type_name.span)
                .ok()?;
        definition.fields.iter().find_map(|field| {
            let inside = moved.iter().filter_map(|path| path.strip_prefix(field.name.as_str()));
            let inside = inside.filter_map(|rest| rest.strip_prefix('.')).collect::<Vec<_>>();
            let apart = self.taken_apart(&types.apply(&field.ty), &inside)?;
            let path = match apart.path.as_str() {
                "" => field.name.clone(),
                path => format!("{}.{path}", field.name),
            };
            Some(TakenApart { path, ..apart })
        })
    }
}

fn ended_without_part(owner: EndedOwner, apart: &TakenApart, span: SourceSpan) -> SemanticError {
    let (type_name, part) = (apart.type_name.to_string(), apart.part.clone());
    let ended = EndedWithoutPart { owner, type_name, part };
    SemanticError { kind: SemanticErrorKind::EndedWithoutPart(ended), span }
}
