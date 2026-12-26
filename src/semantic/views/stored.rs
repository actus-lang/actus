//! The views that a value adds to the binding in a part of which it is stored.

use crate::ast::{Expr, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::{Analyzer, WaitingCheck, expression_span};
use crate::semantic::errors::SemanticError;

use super::observed::{Origin, OriginRoot};
use super::reads::path_prefix;

impl Analyzer {
    /// What the views observe that a part of the type `part` holds once `value` is stored in it,
    /// and the type of what is stored. A part that is a view observes the value itself, as an `abs`
    /// field and an `abs` payload do.
    /// REQ-VIEW-0121
    fn views_stored_in(&self, part: &TypeName, value: &Expr) -> (Origin, Option<TypeName>) {
        match part.reference_role.is_some() {
            true => (self.views_as_view(value), Some(part.clone())),
            false => (self.views_in(value), self.spelled_type(value)),
        }
    }

    /// What a part that is a view observes once it is given `value`. A view that a participant holds
    /// is handed on as it is; the result of a call that is declared `abs` is a view of what the call
    /// observes, and every other value is observed itself.
    /// REQ-VIEW-0121, REQ-CG-0085
    pub(super) fn views_as_view(&self, value: &Expr) -> Origin {
        match value {
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.views_as_view(expression)
            }
            Expr::If { span, .. } | Expr::Case { span, .. } => {
                self.conditional_origin(*span).as_view
            }
            Expr::Call { .. } => self.views_through(value),
            _ if self.is_observed(value) => self.views_in(value),
            _ => self.views_through(value),
        }
    }

    /// Records the views that `value` adds to the binding that `target` starts from: it is stored
    /// in the field of it, or else in an element, which is of the type `part`.
    pub(in crate::semantic) fn record_place_views(
        &mut self,
        (target, field): (&Expr, Option<&str>),
        part: &TypeName,
        (value, mark): (&Expr, usize),
    ) -> Result<(), SemanticError> {
        let Some(index) = self.root_binding_index(target) else { return Ok(()) };
        let span = expression_span(value);
        let mut fields = fields_of(target);
        fields.extend(field.filter(|_| !target.is_element_place()));
        let renewal = (index, value, fields.as_slice());
        let (origin, stored) = self.views_stored_in(part, value);
        if self.model.bindings[index].role == Role::Ins {
            self.reject_views_left_in(index, origin, (value, stored.as_ref()))?;
            self.end_views_of_other_places(renewal, mark, span);
            return Ok(());
        }
        if !self.names_beside(value, &self.model.bindings[index].name, &fields) {
            let target = path_prefix(target);
            let place = field.map_or(format!("{target}[..]"), |field| format!("{target}.{field}"));
            let (place, span) = ((place.as_str(), Some(part)), expression_span(value));
            self.reject_view_of_replaced(index, place, &origin, span)?;
        }
        self.wait_for_carried(&origin, || WaitingCheck::Held {
            binding: index,
            value: value.clone(),
        });
        let origin = match self.renews_part(renewal, &origin) {
            false => origin,
            true => origin.without(OriginRoot::Binding(index)),
        };
        self.hold_own_place(index, &origin, value)?;
        self.hold_views_in_binding(index, &origin, value)?;
        let held = self.binding_held_views.remove(&index).unwrap_or_default();
        self.binding_held_views.insert(index, held.with(origin));
        self.end_views_of_other_places(renewal, mark, span);
        Ok(())
    }

    /// Whether `value` names the participant `participant` only where it names a place beside the
    /// one that is reached through `fields`, so a view in it observes no part of that one. A
    /// scalar is not observed.
    fn names_beside(&self, value: &Expr, participant: &str, fields: &[&str]) -> bool {
        if let Some(root) = value.place_root() {
            let beside = || fields_of(value).iter().zip(fields).any(|(one, other)| one != other);
            return root == participant && beside();
        }
        let parts = value.evaluated_parts().into_iter();
        let parts = parts.filter(|part| self.may_name(part, participant)).collect::<Vec<_>>();
        !chooses(value)
            && !parts.is_empty()
            && parts.into_iter().all(|part| self.names_beside(part, participant, fields))
    }

    /// Whether the place `value`, or a part of it, may be one of `participant` that a view
    /// observes. A scalar is none.
    fn may_name(&self, value: &Expr, participant: &str) -> bool {
        if self.is_scalar_argument(value) {
            return false;
        }
        match value.place_root() {
            Some(root) => root == participant,
            None => {
                let mut parts = value.evaluated_parts().into_iter();
                chooses(value) || parts.any(|part| self.may_name(part, participant))
            }
        }
    }

    /// Whether `value`, stored in the part `fields` of the binding `index`, is a renewal of that
    /// part: it names the binding only at the part or inside it, and by their types no view in it
    /// can be of another place of the binding. A view that a C function gives may be of any place
    /// of what its call observes (REQ-VIEW-0116), so of a participant that is only the part it can
    /// observe only the part, which the check of the replaced part covers. An element is no such
    /// part: which one an index names only a run tells.
    /// REQ-VIEW-0114, REQ-VIEW-0116
    fn renews_part(
        &self,
        (index, value, fields): (usize, &Expr, &[&str]),
        origin: &Origin,
    ) -> bool {
        let name = &self.model.bindings[index].name;
        !fields.is_empty()
            && self.names_within(value, name, fields)
            && !self.may_view_binding(index, value, origin)
    }

    /// Whether `value` names `participant`, and only at the place reached through `fields` or
    /// inside it.
    fn names_within(&self, value: &Expr, participant: &str, fields: &[&str]) -> bool {
        if let Some(root) = value.place_root() {
            let path = fields_of(value);
            return root == participant && path.len() >= fields.len() && path.starts_with(fields);
        }
        let parts = value.evaluated_parts().into_iter();
        let parts = parts.filter(|part| self.may_name(part, participant)).collect::<Vec<_>>();
        !chooses(value)
            && !parts.is_empty()
            && parts.into_iter().all(|part| self.names_within(part, participant, fields))
    }

    /// Whether a view in `value`, whose views observe `origin`, may be of a place of the binding
    /// `index`: its type tells, or it is a foreign view.
    /// REQ-VIEW-0114
    fn may_view_binding(&self, index: usize, value: &Expr, origin: &Origin) -> bool {
        let types = (self.spelled_type(value), self.binding_type_names.get(&index));
        origin.is_any_place()
            || types.0.zip(types.1).is_none_or(|(value, binding)| self.may_view(&value, binding))
    }

    /// Ends the views of the binding `index` that `value`, given to a part of it, took since
    /// `mark`, when no view in it can be of a place of the binding: the part is renewed from
    /// itself, as `w.q = next(q: abs w.q);` does.
    /// REQ-VIEW-0114
    fn end_views_of_other_places(
        &mut self,
        renewal: (usize, &Expr, &[&str]),
        mark: usize,
        span: SourceSpan,
    ) {
        if self.renews_part(renewal, &self.views_in(renewal.1)) {
            self.end_views_of_replaced(renewal.0, mark, span);
        }
    }
}

/// Whether `value` is one of an arm, which the evaluated parts do not tell.
fn chooses(value: &Expr) -> bool {
    matches!(value, Expr::If { .. } | Expr::Case { .. })
}

/// The fields that `place` is reached through, up to the first element.
fn fields_of(place: &Expr) -> Vec<&str> {
    match place {
        Expr::FieldAccess { object, field, .. } => {
            let mut fields = fields_of(object);
            fields.extend((!object.is_element_place()).then_some(field.as_str()));
            fields
        }
        Expr::Grouping { expression: place, .. } | Expr::Index { target: place, .. } => {
            fields_of(place)
        }
        _ => Vec::new(),
    }
}
