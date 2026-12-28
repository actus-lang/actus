//! Assignments to a field or an array element whose place holds an owned
//! value (ADR-0125, bug #126). The value the place held is released after the
//! assigned expression was evaluated and before the new value is stored, as
//! an assignment to a whole owner does. A field that was moved out before
//! holds nothing to release; the assignment makes it owned again.

use crate::ast::{Expr, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::cleanup::{PlaceReplacement, ReplacedPlace};
use crate::semantic::errors::SemanticError;
use crate::semantic::history::{OwnershipCause, OwnershipEventKind, Transition};
use crate::semantic::loans::loan_place_path;
use crate::semantic::state::OwnershipState;
use crate::semantic::structs::root_binding;

impl Analyzer {
    /// Whether the assignment to `object.field` gives a value back to a field
    /// of a partially moved owner: the owner keeps no moved path that the
    /// field lies inside, so the field itself, a path inside it or another
    /// field was moved. Such an assignment is accepted although the owner as
    /// a whole cannot be read; an assignment into a moved value is not.
    /// REQ-CLEAN-0038: an assignment gives a value back to a field that was moved out.
    pub(in crate::semantic) fn assignment_restores_field(
        &self,
        index: usize,
        object: &Expr,
        field: &str,
    ) -> bool {
        let OwnershipState::PartiallyMoved { fields } = &self.model.bindings[index].ownership
        else {
            return false;
        };
        let Some(path) = field_path(object, field) else { return false };
        !fields.iter().any(|moved| path.starts_with(&format!("{moved}.")))
    }

    /// Whether the value that contains an assigned place, or the element that is read, is still
    /// there when the assignment or the read acts: after the index and the assigned value were
    /// evaluated, which can hand `container` over or end the arena that it lies in. Another part
    /// of its owner may have left, and the assigned place itself may have.
    /// REQ-OWN-0123, REQ-OWN-0131
    pub(in crate::semantic) fn ensure_container_held(
        &self,
        container: &Expr,
    ) -> Result<(), SemanticError> {
        let Some((name, span)) = root_binding(container) else {
            return match self.lender_that_left(container) {
                Some(index) => {
                    Err(SemanticError { kind: self.use_after_move(index), span: container.span() })
                }
                None => Ok(()),
            };
        };
        let Some(index) = self.participant(name, span)? else { return Ok(()) };
        self.ensure_arena_alive(index, name, span)?;
        self.ensure_observed_arenas_alive(&self.viewed_by(container), span)?;
        self.ensure_path_held(container, (index, name), span)
    }

    /// The participant that `place` was lent from by a call, as in `line(page: abs p).text`, when
    /// it has left since: what stands after `place` handed it over, or the part of it that the
    /// place lies in. `None` for a place of a value that the expression made itself.
    /// REQ-OWN-0131, REQ-OWN-0123
    pub(in crate::semantic) fn lender_that_left(&self, place: &Expr) -> Option<usize> {
        let mut start = place.ungrouped();
        while let Expr::FieldAccess { object: from, .. } | Expr::Index { target: from, .. } = start
        {
            start = from.ungrouped();
        }
        // The arm of a conditional hands its owner over to the value of the conditional.
        if matches!(start, Expr::If { .. } | Expr::Case { .. }) && !self.is_observed(start) {
            return None;
        }
        let origin = self.viewed_by(place);
        origin.bindings().into_iter().find(|index| match &self.model.bindings[*index].ownership {
            OwnershipState::Active => false,
            OwnershipState::PartiallyMoved { fields } => {
                fields.iter().any(|moved| origin.views_part(*index, moved))
            }
            OwnershipState::Moved | OwnershipState::Dropped => true,
        })
    }

    /// Whether a part of the place `container`, whose path starts at the binding `index` with the
    /// name `name`, may be written: `container` is still there, whatever other part of its owner
    /// has left, and the binding is one that may be written.
    /// REQ-CG-0083, REQ-OWN-0058
    pub(in crate::semantic) fn ensure_part_writable(
        &self,
        container: &Expr,
        (index, name): (usize, &str),
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.ensure_path_held(container, (index, name), span)?;
        self.ensure_arena_alive(index, name, span)?;
        self.ensure_writable_role_and_access(index, name, span)
    }

    /// Whether the place `container` of the binding `index` has not left it, neither alone nor with
    /// a value that it is a part of.
    /// REQ-OWN-0123, REQ-CG-0083
    fn ensure_path_held(
        &self,
        container: &Expr,
        (index, name): (usize, &str),
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let held = match &self.model.bindings[index].ownership {
            OwnershipState::Active => true,
            OwnershipState::PartiallyMoved { fields } => {
                let path = loan_place_path(container);
                let left = |moved: &String| {
                    let inside = path.strip_prefix(moved.as_str());
                    inside.is_some_and(|inside| inside.is_empty() || inside.starts_with('.'))
                };
                !fields.iter().any(left)
            }
            OwnershipState::Moved | OwnershipState::Dropped => false,
        };
        if held { Ok(()) } else { self.ensure_readable(index, name, span) }
    }

    /// Records that the assignment at `span` to the owning field `field` of
    /// `object`, whose declared type is `field_type`, releases the value the
    /// field holds. It runs after the assigned expression was analysed, so a
    /// field that the expression moved (`c.b = grow(b: dat c.b)`) holds
    /// nothing any more and is not released. The field is owned again
    /// afterwards; the paths inside it that were moved are skipped by its
    /// release, and a value with a drop contract is whole there.
    /// REQ-CLEAN-0035, REQ-CLEAN-0037: records the release of the value a field held.
    /// REQ-CLEAN-0038, REQ-CLEAN-0039: a moved field releases nothing, a partly moved one releases
    /// the rest. REQ-CLEAN-0107: the value that the assignment ends is whole when it has a contract.
    pub(in crate::semantic) fn replace_owned_field(
        &mut self,
        object: &Expr,
        field: &str,
        field_type: &TypeName,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(index) = self.root_binding_index(object) else { return Ok(()) };
        let moved_fields = match field_path(object, field) {
            Some(path) => match self.restore_moved_path(index, &path, span) {
                Some(inside) => inside,
                None => return Ok(()),
            },
            // A field of an array element: nothing can be moved out of an
            // element, so the field is always owned.
            None => Vec::new(),
        };
        let place = format!("{}.{field}", self.written_path(object));
        self.ensure_place_ends_whole(&place, field_type, &moved_fields, span)?;
        if !self.type_owns_released_resource(field_type) {
            return Ok(());
        }
        let Some(owner_type) = self.place_type(object) else { return Ok(()) };
        self.model.place_replacements.push(PlaceReplacement {
            span,
            binding_index: index,
            place: ReplacedPlace::Field { owner_type, field: field.to_owned(), moved_fields },
        });
        Ok(())
    }

    /// Records that the assignment at `span` to an element of `target`, an
    /// array of `element_type`, releases the element it replaces. An element
    /// is always owned: moving a value out of an element is rejected, so no
    /// element is ever empty.
    /// REQ-CLEAN-0035, REQ-CLEAN-0037: records the release of the element an assignment replaces.
    pub(in crate::semantic) fn replace_owned_element(
        &mut self,
        target: &Expr,
        element_type: &TypeName,
        span: SourceSpan,
    ) {
        let Some(index) = self.root_binding_index(target) else { return };
        if !self.type_owns_released_resource(element_type) {
            return;
        }
        self.model.place_replacements.push(PlaceReplacement {
            span,
            binding_index: index,
            place: ReplacedPlace::Element { element_type: element_type.clone() },
        });
    }

    /// Makes the field path `path` of the owner `index` owned again. Returns
    /// `None` when the path itself had been moved, so the field holds nothing
    /// to release, and otherwise the moved paths inside it, relative to it.
    fn restore_moved_path(
        &mut self,
        index: usize,
        path: &str,
        span: SourceSpan,
    ) -> Option<Vec<String>> {
        let OwnershipState::PartiallyMoved { fields } = &self.model.bindings[index].ownership
        else {
            return Some(Vec::new());
        };
        let inner = format!("{path}.");
        let whole = fields.iter().any(|moved| moved == path);
        let inside = fields
            .iter()
            .filter_map(|moved| moved.strip_prefix(&inner))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let remaining = fields
            .iter()
            .filter(|moved| moved.as_str() != path && !moved.starts_with(&inner))
            .cloned()
            .collect::<Vec<_>>();
        let restored = if remaining.is_empty() {
            OwnershipState::Active
        } else {
            OwnershipState::PartiallyMoved { fields: remaining }
        };
        if restored != self.model.bindings[index].ownership {
            self.ownership_change_spans.insert(index, span);
            self.record_ownership(
                index,
                restored,
                Transition::new(
                    OwnershipEventKind::Reinitialized,
                    OwnershipCause::FieldAssignment { field: path.to_owned() },
                    span,
                ),
            );
        }
        (!whole).then_some(inside)
    }
}

/// The path of `object.field` inside its root binding (`inner.b` for
/// `c.inner.b`), or `None` when the path passes through an array element.
fn field_path(object: &Expr, field: &str) -> Option<String> {
    match object {
        Expr::Identifier { .. } => Some(field.to_owned()),
        Expr::FieldAccess { object: parent, field: parent_field, .. } => {
            Some(format!("{}.{field}", field_path(parent, parent_field)?))
        }
        _ => None,
    }
}
