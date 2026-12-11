use std::collections::BTreeSet;

use crate::ast::{Argument, EnumPayload, Expr, Role, StructField, StructFieldRole, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::{Analyzer, WaitingCheck, expression_span};
use crate::semantic::errors::SemanticError;
use crate::semantic::origins::{Origin, OriginRoot};
use crate::semantic::ownership::path_prefix;
use crate::semantic::ownership::resources::enum_payload_types;

impl Analyzer {
    /// Whether a value of this type can hold a view: it is a view itself (`abs T`), or a part of
    /// it, at any depth, is one (ADR-0046 2.3).
    /// REQ-VIEW-0103
    pub(in crate::semantic) fn type_holds_view(&self, type_name: &TypeName) -> bool {
        self.some_part(type_name, &mut BTreeSet::new(), &|part| {
            part.reference_role.is_some()
                || self.struct_types.get(&part.name).is_some_and(|definition| {
                    definition.fields.iter().any(|field| is_view_field(&field.role))
                })
        })
    }

    /// Whether the release of a value of this type runs a drop contract that can reach a view. A
    /// view that the value holds is released by its owner.
    /// REQ-VIEW-0105
    pub(in crate::semantic) fn release_acts(&self, type_name: &TypeName) -> bool {
        let contracts = self.drop_types.iter().map(|name| name.split('[').next().unwrap_or(name));
        let contracts = contracts.collect::<BTreeSet<_>>();
        self.some_part(type_name, &mut BTreeSet::new(), &|part| {
            part.reference_role.is_none()
                && contracts.contains(part.name.as_str())
                && self.type_holds_view(part)
        })
    }

    /// Whether a value of the type `holder` may hold a view of a place of a value of the type
    /// `owner`: a view in it is of a type that the owner owns.
    /// REQ-VIEW-0104, REQ-VIEW-0114
    pub(in crate::semantic) fn may_view(&self, holder: &TypeName, owner: &TypeName) -> bool {
        let (viewed, _) = self.viewed_and_owned(holder);
        let (_, owned) = self.viewed_and_owned(owner);
        viewed.iter().any(|view| owned.iter().any(|place| self.may_be_one_type(view, place)))
    }

    /// Whether a value of `type_name` has a place that a view can be of, and not views alone.
    pub(super) fn holds_a_place(&self, type_name: &TypeName) -> bool {
        self.viewed_and_owned(type_name).1.iter().any(|part| part.language_enum().is_none())
    }

    /// The types that the views in a value of `type_name` are of, and the types that it owns.
    pub(super) fn viewed_and_owned(
        &self,
        type_name: &TypeName,
    ) -> (BTreeSet<TypeName>, BTreeSet<TypeName>) {
        let (mut viewed, mut owned) = (BTreeSet::new(), BTreeSet::new());
        let mut parts = vec![type_name.clone()];
        while let Some(part) = parts.pop() {
            if part.reference_role.is_some() {
                viewed.insert(TypeName { reference_role: None, ..part });
            } else if owned.insert(part.clone()) {
                parts.extend(self.parts_of(&part));
            }
        }
        (viewed, owned)
    }

    /// The types of the parts of a value of `type_name`; the type of a view has its role.
    fn parts_of(&self, type_name: &TypeName) -> Vec<TypeName> {
        let (name, arguments) = (type_name.name.as_str(), &type_name.arguments);
        let (parameters, parts): (_, Vec<TypeName>) =
            if let Some(definition) = self.struct_types.get(name) {
                let part = |field: &StructField| match is_view_field(&field.role) {
                    true => TypeName { reference_role: Some(Role::Abs), ..field.ty.clone() },
                    false => field.ty.clone(),
                };
                (&definition.generic_parameters, definition.fields.iter().map(part).collect())
            } else if let Some(definition) = self.enum_types.get(name) {
                let payloads = enum_payload_types(&definition.variants);
                (&definition.generic_parameters, payloads.into_iter().cloned().collect())
            } else {
                return arguments.clone();
            };
        let given = TypeSubstitution::for_type(name, parameters, arguments, type_name.span)
            .expect("the arguments of a type that was accepted fit its parameters");
        parts.iter().map(|part| given.apply(part)).collect()
    }

    /// Whether `one` and `other` name one type, or may where the type parameters of the verb are
    /// given their types.
    fn may_be_one_type(&self, one: &TypeName, other: &TypeName) -> bool {
        let given = |parameter: &TypeName, ty: &TypeName| {
            self.is_participant_parameter(&parameter.name)
                && !self.type_is_scalar(ty)
                && !mentions(ty, &parameter.name)
        };
        one.name == other.name || given(one, other) || given(other, one)
    }

    /// Whether `found` holds for `type_name` or for a part that a value of it owns, at any depth.
    /// The parts of a declaration are searched once.
    pub(in crate::semantic) fn some_part<'a>(
        &'a self,
        type_name: &'a TypeName,
        searched: &mut BTreeSet<&'a str>,
        found: &dyn Fn(&TypeName) -> bool,
    ) -> bool {
        if found(type_name) {
            return true;
        }
        if type_name.reference_role.is_some() {
            return false;
        }
        let mut parts = type_name.arguments.iter().collect::<Vec<_>>();
        if let Some((name, definition)) = self.struct_types.get_key_value(&type_name.name)
            && searched.insert(name)
        {
            let owned = definition.fields.iter().filter(|field| !is_view_field(&field.role));
            parts.extend(owned.map(|field| &field.ty));
        }
        if let Some((name, definition)) = self.enum_types.get_key_value(&type_name.name)
            && searched.insert(name)
        {
            for variant in &definition.variants {
                match &variant.payload {
                    EnumPayload::Unit => {}
                    EnumPayload::Tuple(types) => parts.extend(types),
                    EnumPayload::Struct(fields) => {
                        parts.extend(fields.iter().map(|field| &field.ty))
                    }
                }
            }
        }
        parts.into_iter().any(|part| self.some_part(part, searched, found))
    }

    /// Freezes the sources of a call whose result can hold a view of them
    /// (ADR-0046 2.3). A callee may return an aggregate that holds a view of
    /// any of its `abs` parameters, and the caller does not track which one,
    /// so every non-scalar argument passed to an `abs` parameter is borrowed
    /// exactly as `Holder { view: source }` would borrow it: frozen until the
    /// end of the block that receives the result, with the same diagnostics
    /// for a later drop, move or mutation. A result that cannot hold a view,
    /// or a `-> abs` result (tracked by its origin), borrows nothing.
    /// REQ-VIEW-0020, REQ-VIEW-0021: a result that can hold a view freezes every non-scalar `abs`
    /// argument. REQ-VIEW-0022: a chained call freezes the holder it reads from.
    pub(in crate::semantic) fn register_call_result_views(
        &mut self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &crate::semantic::calls::VerbSignature,
    ) -> Result<(), SemanticError> {
        let holds_view = signature.return_access != Some(crate::ast::ReturnAccess::Abs)
            && signature.return_type_name.as_ref().is_some_and(|ty| self.type_holds_view(ty));
        if !holds_view {
            return Ok(());
        }
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            let scalar = self
                .expression_type_name(&argument.expression)
                .is_some_and(|name| self.names_value_type(&name));
            if signature.params[*parameter_index].1 == Role::Abs && !scalar {
                self.register_view_borrow(
                    &argument.expression,
                    expression_span(&argument.expression),
                )?;
            }
        }
        Ok(())
    }

    /// Records what the generic verb `declared` may leave in the participants that the call lends
    /// it: a value of a type parameter that another argument hands it, with the views in it. The
    /// verb does not know them, so the caller takes every one for left.
    /// REQ-VIEW-0115
    pub(in crate::semantic) fn record_views_left_by(
        &mut self,
        declared: &crate::semantic::calls::VerbSignature,
        arguments: &[Argument],
    ) -> Result<(), SemanticError> {
        let generic = declared.generic_participants(arguments);
        for (position, (role, lent)) in generic.iter().enumerate() {
            let lent = &lent.expression;
            let held = self.resolved_type_name(lent).filter(|ty| self.type_holds_view(ty));
            let Some(held) = held.filter(|_| **role == Role::Ins) else { continue };
            for (other, (role, value)) in generic.iter().enumerate() {
                if other != position && **role != Role::Abs {
                    self.keep_temporary_views(&value.expression);
                    let mark = self.next_borrow_id;
                    self.record_place_views((lent, None), &held, (&value.expression, mark))?;
                }
            }
        }
        Ok(())
    }

    /// A value that leaves the verb may hold only views of what the caller knows: of the verb's
    /// own `abs` parameters, and of what a participant that the caller lent or handed over holds
    /// (ADR-0021, ADR-0046 2.3). A view of a participant of the verb or of a value that nothing
    /// holds would dangle after the verb returns, so it is rejected at the expression.
    /// REQ-VIEW-0013, REQ-VIEW-0033: a view of a local cannot be returned. REQ-DIAG-0001: the
    /// error names the field, the origin and its scope.
    pub(in crate::semantic) fn reject_escaping_views(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let origin = self.views_in(expression);
        self.wait_for_carried(&origin, || WaitingCheck::Escaping { value: expression.clone() });
        self.reject_escaping_origin(&origin, expression)
    }

    /// [`Analyzer::reject_escaping_views`] of the error that a `?` after `operand` hands to the
    /// caller.
    /// REQ-VIEW-0111
    pub(in crate::semantic) fn reject_escaping_error(
        &mut self,
        operand: &Expr,
    ) -> Result<(), SemanticError> {
        let Some(result) = self.enum_type_application(operand) else {
            panic!("internal compiler error: the operand of a `?` has no type")
        };
        match result.arguments.get(1).is_some_and(|error| self.type_holds_view(error)) {
            true => self.reject_escaping_views(operand),
            false => Ok(()),
        }
    }

    /// [`Analyzer::reject_escaping_views`] of `value`, whose views observe `origin`.
    pub(in crate::semantic) fn reject_escaping_origin(
        &self,
        origin: &Origin,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let escaping = origin.roots().find_map(|root| match root {
            OriginRoot::Parameter(_) | OriginRoot::Handed(_) | OriginRoot::Carried { .. } => None,
            OriginRoot::Binding(index) => Some(Some(index)),
            OriginRoot::Temporary(_) => Some(None),
        });
        let Some(origin) = escaping else { return Ok(()) };
        Err(self.escaping_field_view(value, origin, expression_span(value)))
    }

    /// The part of the check of `origin` that depends on a loop waits for the end of it.
    /// REQ-VIEW-0110
    fn wait_for_carried(&mut self, origin: &Origin, check: impl FnOnce() -> WaitingCheck) {
        let carried = origin.carried();
        if !carried.is_none() {
            self.wait_for_loop(carried, check());
        }
    }

    /// REQ-VIEW-0104: what is stored in a place of the `ins` participant `participant` goes back
    /// to the caller with it, so it holds only what the participant held: no view of a participant
    /// of the action, neither of one that it observes nor of one that it owns, and of no value
    /// that nothing holds. An instance of a generic verb stores what it was handed for a value of
    /// a type parameter; its caller knows what such a value holds (REQ-VIEW-0115).
    fn reject_views_left_in(
        &mut self,
        participant: usize,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let origin = self.views_in(value);
        let check = || WaitingCheck::Lent { participant, value: value.clone() };
        self.wait_for_carried(&origin, check);
        self.reject_origin_left_in(participant, &origin, value)
    }

    /// [`Analyzer::reject_views_left_in`] of `value`, whose views observe `origin`.
    pub(in crate::semantic) fn reject_origin_left_in(
        &self,
        participant: usize,
        origin: &Origin,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let types = (self.resolved_type_name(value), self.binding_type_names.get(&participant));
        let views_it = match types {
            (Some(value), Some(participant)) => {
                origin.is_any_place() || self.may_view(&value, participant)
            }
            _ => true,
        };
        let foreign = self.view_of_origin_left(participant, (origin, true), value);
        match self.view_of_origin_left(participant, (origin, views_it), value) {
            Some(error) => return Err(error),
            None => foreign.into_iter().for_each(|error| self.reject_if_foreign(origin, error)),
        }
        Ok(())
    }

    /// The error of a view in `value` of `origin` that is left in the participant `participant`,
    /// where `views_it` says whether one may be a view of a place of the participant itself.
    /// REQ-VIEW-0104
    fn view_of_origin_left(
        &self,
        participant: usize,
        (origin, views_it): (&Origin, bool),
        value: &Expr,
    ) -> Option<SemanticError> {
        let left = origin.roots().find_map(|root| match root {
            OriginRoot::Handed(index) if index == participant || self.accepted => None,
            OriginRoot::Binding(index) if index == participant && !views_it => None,
            OriginRoot::Parameter(index)
            | OriginRoot::Binding(index)
            | OriginRoot::Handed(index) => Some(Some(index)),
            OriginRoot::Temporary(_) => Some(None),
            OriginRoot::Carried { .. } => None,
        });
        let lent = self.model.bindings[participant].name.clone();
        left.map(|origin| self.view_left_in(lent, value, origin))
    }

    /// Records what `value`, which the binding `index` is declared with or assigned, carries into
    /// it: its arena and its views.
    pub(in crate::semantic) fn record_binding_provenance(
        &mut self,
        index: usize,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        self.record_binding_arena_provenance(index, value);
        if self.model.bindings[index].role == Role::Ins {
            return self.reject_views_left_in(index, value);
        }
        let origin = self.views_in(value);
        let name = &self.model.bindings[index].name;
        let replaced = (name.as_str(), self.binding_type_names.get(&index));
        self.reject_view_of_replaced(index, replaced, &origin, expression_span(value))?;
        // The value that ends has no place that a view in the new one can be of.
        let origin = origin.without(OriginRoot::Binding(index));
        self.wait_for_carried(&origin, || WaitingCheck::Held {
            binding: index,
            value: value.clone(),
        });
        self.hold_views_in_binding(index, &origin, value)?;
        self.binding_held_views.insert(index, origin);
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
        if self.model.bindings[index].role == Role::Ins {
            self.reject_views_left_in(index, value)?;
            self.end_views_of_other_places(renewal, mark, span);
            return Ok(());
        }
        let origin = self.views_in(value);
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
        let types = (self.resolved_type_name(value), self.binding_type_names.get(&index));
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

/// Whether the type parameter `parameter` is a part of the type `type_name`.
fn mentions(type_name: &TypeName, parameter: &str) -> bool {
    type_name.names_any(&|name| name == parameter)
}

/// Whether a struct field of this role holds a view.
fn is_view_field(role: &StructFieldRole) -> bool {
    matches!(role, StructFieldRole::Abs | StructFieldRole::Ins)
}
