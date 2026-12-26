//! What views observe (ADR-0046 2.3, ADR-0146): the participants whose places a view lies in.
//!
//! A value takes part in a view in two ways. `viewed_by` gives what a view of the value observes,
//! as `ref value` or an `abs` field that names it does. `views_in` gives what the views observe
//! that the value itself holds. Both are asked of a value after its analysis, and both give an
//! answer for every expression: whoever freezes an owner, judges what may be returned or decides
//! what a longer-lived place may hold reads them from here.

use crate::ast::{
    Argument, Expr, Holding, NodeId, Param, ReturnAccess, Role, StructFieldInit, StructFieldRole,
    TypeName,
};
use crate::lexer::SourceSpan;

use super::observed::{Origin, OriginRoot};
use super::returned::is_view_source;
use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::{Analyzer, JudgedNode};
use crate::semantic::calls::VerbSignature;
use crate::semantic::enums::payload_slots;
use crate::semantic::loans::loan_place_path;

impl Analyzer {
    /// REQ-VIEW-0102: what a view of `value` observes. A place, and a part of it, is the
    /// participant's that it starts from; the result of a verb or a role method declared `-> abs`,
    /// and of `raw_slice`, is a place of what the call observes (REQ-VIEW-0062, REQ-VIEW-0065,
    /// REQ-VIEW-0072); a conditional is a place of what any arm is (REQ-VIEW-0094); every other
    /// value is made where it is written, and nothing holds it.
    pub(in crate::semantic) fn viewed_by(&self, value: &Expr) -> Origin {
        match value {
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
            | Expr::Cast { .. } => Origin::none(),
            Expr::Identifier { name, span, .. } => self.viewed_by_binding(name, *span),
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.viewed_by(expression)
            }
            // A field that is a view is a place of what the views of its holder observe.
            Expr::FieldAccess { object, field, .. }
                if self.view_field_role(object, field).is_some() =>
            {
                self.views_in(object)
            }
            Expr::FieldAccess { object: base, .. } | Expr::Index { target: base, .. } => match self
                .owner_of_part(base)
            {
                Some(owner) => Origin::of_part(OriginRoot::Binding(owner), loan_place_path(value)),
                None => self.viewed_by(base),
            },
            Expr::Call { callee, arguments, .. } => {
                self.viewed_by_call(callee, arguments, JudgedNode::of(value))
            }
            Expr::If { id, .. } | Expr::Case { id, .. } => self.conditional_origin(*id).viewed,
            Expr::Try { expression, .. } if self.is_observed(value) => self.views_in(expression),
            Expr::Constructor { .. }
            | Expr::StructLit { .. }
            | Expr::BufferLiteral { .. }
            | Expr::Try { .. } => self.unheld(),
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
        }
    }

    /// REQ-VIEW-0102: what the views observe that `value` holds: the `abs` fields of a struct
    /// literal and the `abs` payload of a constructor, what a binding was given, the union over
    /// the arms of a conditional (REQ-VIEW-0025), and for the result of a call what every
    /// participant that it observes is and what every participant holds (REQ-VIEW-0020).
    pub(in crate::semantic) fn views_in(&self, value: &Expr) -> Origin {
        if !self.holds_view(value) {
            return Origin::none();
        }
        match value {
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. }
            | Expr::BufferLiteral { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
            | Expr::Cast { .. } => Origin::none(),
            Expr::Borrow { expression, .. }
            | Expr::Grouping { expression, .. }
            | Expr::Try { expression, .. } => self.views_in(expression),
            Expr::If { id, .. } | Expr::Case { id, .. } => self.conditional_origin(*id).held,
            Expr::Identifier { name, span, .. } => self.views_in_binding(name, *span),
            Expr::FieldAccess { object: base, .. } if Self::reads_temporary(value) => {
                self.views_of_taken_part(value, self.views_in(base))
            }
            Expr::FieldAccess { object: base, .. } | Expr::Index { target: base, .. } => {
                self.views_in(base)
            }
            Expr::StructLit { name, fields, resolved_type, .. } => {
                self.views_in_literal(name, resolved_type.as_ref(), fields)
            }
            Expr::Constructor { enum_type, variant, arguments, .. } => {
                self.views_in_payload(enum_type, variant, arguments)
            }
            Expr::Call { callee, arguments, .. } => self.views_in_call(value, callee, arguments),
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
        }
    }

    /// What the views observe that `part` holds, a field of a value that nothing holds, whose views
    /// observe `origin`: of the participants of `origin`, those of which a view in a value of its
    /// type can be. A foreign view may be of any place, and so may one in a type parameter.
    /// REQ-VIEW-0123
    fn views_of_taken_part(&self, part: &Expr, origin: Origin) -> Origin {
        let known = |part: &TypeName| !origin.is_any_place() && !self.owns_type_parameter(part);
        let Some(part) = self.spelled_type(part).filter(known) else { return origin };
        let owners = origin.bindings().into_iter();
        let unseen = owners.filter(|owner| {
            let owner = self.binding_type_names.get(owner);
            owner.is_some_and(|owner| !self.may_view(&part, owner))
        });
        unseen.fold(origin.clone(), |origin, owner| origin.without(OriginRoot::Binding(owner)))
    }

    /// What an `abs` slot that `value` is given to holds: a view of the value, and through it
    /// the views that the value holds.
    pub(in crate::semantic) fn views_through(&self, value: &Expr) -> Origin {
        self.viewed_by(value).with(self.views_in(value))
    }

    /// A value that nothing holds: its storage lasts for the body of the verb, or for one
    /// turn of the loop that it is made in.
    pub(super) fn unheld(&self) -> Origin {
        let depth = self.loop_boundaries.last().map_or(1, |boundary| boundary + 1);
        Origin::of(OriginRoot::Temporary(depth))
    }

    /// REQ-VIEW-0062: a view of an `abs` binding is a view of what the binding observes.
    fn viewed_by_binding(&self, name: &str, span: SourceSpan) -> Origin {
        let Some(index) = self.named_binding(name, span) else { return Origin::none() };
        match self.binding_origins.get(&index) {
            Some(origin) => origin.clone(),
            None if self.model.bindings[index].role == Role::Abs => {
                panic!("internal compiler error: what the binding `{name}` observes is not known")
            }
            None => Origin::of(OriginRoot::Binding(index)),
        }
    }

    /// The binding that the place `base` is a part of. None where the path leads through a view: a
    /// part of what a view observes lies where the view does.
    fn owner_of_part(&self, base: &Expr) -> Option<usize> {
        match base {
            Expr::Identifier { name, span, .. } => {
                let index = self.named_binding(name, *span)?;
                (!self.binding_origins.contains_key(&index)
                    && self.model.bindings[index].role != Role::Abs)
                    .then_some(index)
            }
            Expr::FieldAccess { object, field, .. } => match self.view_field_role(object, field) {
                Some(_) => None,
                None => self.owner_of_part(object),
            },
            Expr::Index { target, .. } => self.owner_of_part(target),
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.owner_of_part(expression)
            }
            _ => None,
        }
    }

    /// What the views observe that the binding `name` holds, whose type holds views.
    fn views_in_binding(&self, name: &str, span: SourceSpan) -> Origin {
        let Some(index) = self.named_binding(name, span) else { return Origin::none() };
        self.binding_held_views.get(&index).cloned().unwrap_or_else(|| {
            panic!("internal compiler error: what the binding `{name}` holds is not known")
        })
    }

    /// The binding that `name` names; none for a constant, which is the same in every place.
    pub(in crate::semantic) fn named_binding(&self, name: &str, span: SourceSpan) -> Option<usize> {
        self.participant(name, span).unwrap_or_else(|_| {
            panic!("internal compiler error: the origin of the unknown binding `{name}` is asked")
        })
    }

    /// REQ-VIEW-0060: a scalar argument is a value, and no view observes it.
    fn viewed_by_call(&self, callee: &str, arguments: &[Argument], call: JudgedNode) -> Origin {
        if let Some(signature) = self.call_signature(call.id) {
            if signature.return_access != Some(ReturnAccess::Abs) {
                return self.unheld();
            }
            return participants(signature, arguments)
                .filter(|(role, _, value)| **role == Role::Abs && !self.is_scalar_value(value))
                .map(|(_, _, value)| self.viewed_by(value))
                .collect::<Origin>()
                .given_by(call.span, self.gives_any_place(signature));
        }
        if self.makes_raw_slice_view(callee) {
            return arguments
                .first()
                .map_or_else(Origin::none, |buffer| self.viewed_by(&buffer.expression));
        }
        if self.is_placement(callee) {
            return arguments
                .first()
                .map_or_else(Origin::none, |arena| self.viewed_by(&arena.expression));
        }
        self.unheld()
    }

    fn views_in_call(&self, call: &Expr, callee: &str, arguments: &[Argument]) -> Origin {
        if let Some(signature) = self.call_signature(call.id()) {
            return participants(signature, arguments)
                .map(|(role, _, value)| match role {
                    Role::Abs if !self.is_scalar_value(value) => self.views_through(value),
                    Role::Abs | Role::Erg | Role::Dat | Role::Ins => self.views_in(value),
                })
                .collect::<Origin>()
                .given_by(call.span(), self.gives_any_place(signature));
        }
        match (callee, self.spelled_type(call)) {
            ("Ok" | "Err", Some(result)) => self.views_in_payload(&result, callee, arguments),
            // An action of the language holds what its participants hold.
            _ => arguments.iter().map(|argument| self.views_in(&argument.expression)).collect(),
        }
    }

    /// The views that the literal of the struct or the pack `name` puts into its fields. A field
    /// of a pack is a value.
    fn views_in_literal(
        &self,
        name: &str,
        resolved: Option<&TypeName>,
        fields: &[StructFieldInit],
    ) -> Origin {
        let name = resolved.map_or(name, |ty| ty.name.as_str());
        let role = |field: &StructFieldInit| match self.struct_field(name, &field.name) {
            Some(declared) => declared.role.clone(),
            None if self.pack_types.contains_key(name) => StructFieldRole::Value,
            None => panic!("internal compiler error: `{name}` has no field `{}`", field.name),
        };
        fields
            .iter()
            .map(|field| match role(field) {
                StructFieldRole::Abs | StructFieldRole::Ins => self.views_through(&field.value),
                StructFieldRole::Erg | StructFieldRole::Value => self.views_in(&field.value),
            })
            .collect()
    }

    /// The views that the payload `arguments` of `variant` puts into a value of `enum_type`.
    /// REQ-VIEW-0017, REQ-VIEW-0018
    fn views_in_payload(
        &self,
        enum_type: &TypeName,
        variant: &str,
        arguments: &[Argument],
    ) -> Origin {
        arguments
            .iter()
            .enumerate()
            .map(|(position, argument)| {
                let value = &argument.expression;
                match self.payload_is_view(enum_type, variant, (position, arguments)) {
                    true => self.views_through(value),
                    false => self.views_in(value),
                }
            })
            .collect()
    }

    /// Whether the payload slot that the argument at `position` of `arguments` stands for
    /// ([`payload_slots::slots_stood_for`]) is a view, in the value of `enum_type` that the
    /// constructor of `variant` makes.
    /// REQ-TYPE-0057, REQ-VIEW-0018
    pub(in crate::semantic) fn payload_is_view(
        &self,
        enum_type: &TypeName,
        variant: &str,
        (position, arguments): (usize, &[Argument]),
    ) -> bool {
        let unknown = || -> ! {
            panic!(
                "internal compiler error: `{variant}` of `{}` has no such payload",
                enum_type.name
            )
        };
        let Some(definition) = self.enum_types.get(&enum_type.name) else { unknown() };
        let declared = definition.variants.iter().find(|found| found.name == variant);
        let Some(declared) = declared else { unknown() };
        let substitution = TypeSubstitution::for_type(
            &enum_type.name,
            &definition.generic_parameters,
            &enum_type.arguments,
            enum_type.span,
        );
        let Ok(given) = substitution else { unknown() };
        let slots = payload_slots::declared_slots(&declared.payload);
        let slots = slots.into_iter().map(|(name, slot)| (name, given.apply(slot)));
        let slots = slots.collect::<Vec<_>>();
        let holds = slots.iter().map(|(name, slot)| (name.as_str(), !slot.holds_nothing()));
        let holds = holds.collect::<Vec<_>>();
        let names = payload_slots::argument_names(arguments);
        let by_names = |_| payload_slots::slots_stood_for(names.iter().copied(), &holds);
        let stood_for = self.judged_slots(&names, &holds).unwrap_or_else(by_names);
        let Some(slot) = stood_for.get(position).copied().flatten() else { unknown() };
        slots[slot].1.reference_role.is_some()
    }

    /// Whether `value`, which the analysis has judged, is read as a value where it is observed: a
    /// scalar, or a `String`, which a literal can be.
    /// REQ-CG-0079
    pub(in crate::semantic) fn is_scalar_value(&self, value: &Expr) -> bool {
        self.type_of(value)
            .filter(|held| held.holding == Holding::Owned)
            .is_some_and(|held| self.is_scalar_type(held) || held.is_language_type("String"))
    }

    /// Whether a call of `callee` is the intrinsic `raw_slice`, whose result is an `abs` view of
    /// its buffer argument; a verb the program declares under that name is an ordinary call.
    pub(super) fn makes_raw_slice_view(&self, callee: &str) -> bool {
        callee == "raw_slice" && !self.signatures.contains_key(callee)
    }

    /// Whether `callee` is the action of the language that places a value in an arena.
    pub(super) fn is_placement(&self, callee: &str) -> bool {
        callee == "place" && !self.signatures.contains_key(callee)
    }

    /// The signature that `call`, which was analysed, took: of a verb, a role method,
    /// a C function or the instance of a generic verb. `None` for an action of the language.
    pub(in crate::semantic) fn call_signature(&self, call: NodeId) -> Option<&VerbSignature> {
        self.nodes.call_signatures.get(&call)
    }
}

impl Analyzer {
    /// What a view of the parameter `parameter`, and the views that it holds, observe.
    /// REQ-VIEW-0058: an `abs self` receiver is the source. REQ-VIEW-0060: a scalar is not an origin.
    pub(in crate::semantic) fn record_parameter_origin(
        &mut self,
        binding: usize,
        parameter: &Param,
        parameter_type: &TypeName,
    ) {
        if parameter.role == Role::Abs {
            if is_view_source(parameter_type) {
                self.view_sources.push(binding);
            }
            let viewed = match self.is_value_type(parameter_type) {
                true => Origin::none(),
                false => Origin::of(OriginRoot::Parameter(binding)),
            };
            self.binding_origins.insert(binding, viewed);
        }
        if self.type_holds_view(parameter_type) {
            let held = match parameter.role {
                Role::Abs => OriginRoot::Parameter(binding),
                Role::Erg | Role::Dat | Role::Ins => OriginRoot::Handed(binding),
            };
            self.binding_held_views.insert(binding, Origin::of(held));
        }
    }

    /// Records what the `abs` binding `index` observes: what `initializer` does, and itself
    /// when it keeps a value that nothing else holds.
    /// REQ-VIEW-0102
    pub(in crate::semantic) fn record_view_origin(
        &mut self,
        index: usize,
        initializer: &Expr,
    ) -> Origin {
        let origin = self.viewed_by(initializer).kept_by(index);
        self.binding_origins.insert(index, origin.clone());
        origin
    }
}

/// The role, the type and the value of each participant of a call, as `signature` declares it.
fn participants<'a>(
    signature: &'a VerbSignature,
    arguments: &'a [Argument],
) -> impl Iterator<Item = (&'a Role, &'a TypeName, &'a Expr)> {
    arguments.iter().enumerate().filter_map(|(position, argument)| {
        let (_, role, ty) = signature.parameter_of(position, argument)?;
        Some((role, ty, &argument.expression))
    })
}
