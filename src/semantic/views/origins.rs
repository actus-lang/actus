//! What views observe (ADR-0046 2.3, ADR-0146): the participants whose places a view lies in.
//!
//! A value takes part in a view in two ways. `viewed_by` gives what a view of the value observes,
//! as `ref value` or an `abs` field that names it does. `views_in` gives what the views observe
//! that the value itself holds. Both are asked of a value after its analysis, and both give an
//! answer for every expression: whoever freezes an owner, judges what may be returned or decides
//! what a longer-lived place may hold reads them from here.

use std::collections::BTreeSet;

use crate::ast::{
    Argument, Expr, Param, ReturnAccess, Role, StructFieldInit, StructFieldRole, TypeName,
};
use crate::lexer::SourceSpan;

use super::held::HeldViews;
use super::returned::is_view_source;
use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::VerbSignature;
use crate::semantic::enums::payload_slots;

/// A participant that a view observes.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum OriginRoot {
    /// An `abs` parameter, by its binding: a participant that the caller keeps.
    Parameter(usize),
    /// A binding: an owner, a participant lent with `ins`, or an `abs` binding that keeps a value
    /// that nothing else holds.
    Binding(usize),
    /// What the participant that the caller handed over or lent holds: a view of a place that only
    /// the caller knows.
    Handed(usize),
    /// A value that nothing holds. It ends with the scope at this depth, the body of the verb or
    /// of the loop that the statement stands in.
    Temporary(usize),
    /// What the views observe that `binding` holds where a turn of the loop at `level` begins,
    /// which is known when the loop was analysed.
    Carried { level: usize, binding: usize },
}

/// The participants that a view, or every view of a value, observes. None for a literal.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Origin {
    roots: BTreeSet<OriginRoot>,
    /// Whether a view may be one of any place of a participant, and not only of one that its type
    /// tells.
    any_place: bool,
    /// The calls that give a view. One that gives a foreign view gives one of any place.
    calls: BTreeSet<SourceSpan>,
}

impl Origin {
    pub(in crate::semantic) fn of(root: OriginRoot) -> Self {
        Self { roots: BTreeSet::from([root]), ..Self::none() }
    }

    pub(in crate::semantic) fn none() -> Self {
        Self::default()
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = OriginRoot> + '_ {
        self.roots.iter().copied()
    }

    pub(in crate::semantic) fn bindings(&self) -> Vec<usize> {
        self.roots()
            .filter_map(|root| match root {
                OriginRoot::Binding(index) => Some(index),
                _ => None,
            })
            .collect()
    }

    pub(in crate::semantic) fn with(mut self, other: Self) -> Self {
        self.roots.extend(other.roots);
        self.any_place |= other.any_place;
        self.calls.extend(other.calls);
        self
    }

    /// The origin of what `call` gives, which is of any place of its participants when
    /// `any_place` holds.
    /// REQ-VIEW-0116
    fn given_by(mut self, call: SourceSpan, any_place: bool) -> Self {
        self.any_place |= any_place;
        self.calls.insert(call);
        self
    }

    pub(super) fn is_any_place(&self) -> bool {
        self.any_place
    }

    pub(in crate::semantic) fn calls(&self) -> &BTreeSet<SourceSpan> {
        &self.calls
    }

    /// What the origin says of `roots`.
    fn of_roots(&self, roots: BTreeSet<OriginRoot>) -> Self {
        Self { roots, any_place: self.any_place, calls: self.calls.clone() }
    }

    /// The origin without the participant `root`.
    pub(in crate::semantic) fn without(&self, root: OriginRoot) -> Self {
        self.of_roots(self.roots().filter(|other| *other != root).collect())
    }

    /// The part of the origin that is known when a loop was analysed.
    pub(in crate::semantic) fn carried(&self) -> Self {
        let carried = self.roots().filter(|root| matches!(root, OriginRoot::Carried { .. }));
        self.of_roots(carried.collect())
    }

    pub(in crate::semantic) fn is_none(&self) -> bool {
        self.roots.is_empty()
    }

    /// The origin, where `head` is what the bindings hold where a turn of the loop at `level`
    /// begins.
    /// REQ-VIEW-0110
    pub(in crate::semantic) fn in_every_turn(&self, level: usize, head: &HeldViews) -> Self {
        let roots = self.roots().map(|root| match root {
            OriginRoot::Carried { level: found, binding } if found == level => {
                head[&binding].clone()
            }
            root => Self::of(root),
        });
        roots.collect::<Self>().with(self.of_roots(BTreeSet::new()))
    }

    /// The same participants, where `keeper` holds the values that nothing held.
    /// REQ-CLEAN-0082
    fn kept_by(self, keeper: usize) -> Self {
        let root = |root| match root {
            OriginRoot::Temporary(_) => OriginRoot::Binding(keeper),
            other => other,
        };
        self.of_roots(self.roots().map(root).collect())
    }
}

impl FromIterator<Origin> for Origin {
    fn from_iter<I: IntoIterator<Item = Origin>>(origins: I) -> Self {
        origins.into_iter().fold(Self::none(), Self::with)
    }
}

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
            Expr::FieldAccess { object: base, .. } | Expr::Index { target: base, .. } => {
                self.viewed_by(base)
            }
            Expr::Call { callee, arguments, span, .. } => {
                self.viewed_by_call(callee, arguments, *span)
            }
            Expr::If { span, .. } | Expr::Case { span, .. } => {
                self.conditional_origin(*span).viewed
            }
            Expr::Try { expression, .. } if self.is_view_value(value) => self.views_in(expression),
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
        let holds = |ty: TypeName| self.type_holds_view(&ty);
        if !self.resolved_type_name(value).is_none_or(holds) {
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
            Expr::If { span, .. } | Expr::Case { span, .. } => self.conditional_origin(*span).held,
            Expr::Identifier { name, span, .. } => self.views_in_binding(name, *span),
            Expr::FieldAccess { object: base, .. } | Expr::Index { target: base, .. } => {
                self.views_in(base)
            }
            Expr::StructLit { name, fields, resolved_type, .. } => {
                self.views_in_literal(name, resolved_type.as_ref(), fields)
            }
            Expr::Constructor { enum_type, variant, arguments, .. } => {
                self.views_in_payload(enum_type, variant, arguments)
            }
            Expr::Call { callee, arguments, span, .. } => {
                self.views_in_call(value, callee, arguments, *span)
            }
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
        }
    }

    /// What an `abs` slot that `value` is given to holds: a view of the value, and through it
    /// the views that the value holds.
    fn views_through(&self, value: &Expr) -> Origin {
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

    /// What the views observe that the binding `name` holds, whose type holds views.
    fn views_in_binding(&self, name: &str, span: SourceSpan) -> Origin {
        let Some(index) = self.named_binding(name, span) else { return Origin::none() };
        self.binding_held_views.get(&index).cloned().unwrap_or_else(|| {
            panic!("internal compiler error: what the binding `{name}` holds is not known")
        })
    }

    /// The binding that `name` names; none for a constant, which is the same in every place.
    pub(in crate::semantic) fn named_binding(&self, name: &str, span: SourceSpan) -> Option<usize> {
        if self.is_constant_name(name) || self.is_const_generic_parameter(name) {
            return None;
        }
        Some(self.binding(name, span).unwrap_or_else(|_| {
            panic!("internal compiler error: the origin of the unknown binding `{name}` is asked")
        }))
    }

    /// REQ-VIEW-0060: a scalar argument is a value, and no view observes it.
    fn viewed_by_call(&self, callee: &str, arguments: &[Argument], span: SourceSpan) -> Origin {
        if let Some(signature) = self.call_signature(span) {
            if signature.return_access != Some(ReturnAccess::Abs) {
                return self.unheld();
            }
            return participants(signature, arguments)
                .filter(|(role, _, value)| **role == Role::Abs && !self.is_scalar_value(value))
                .map(|(_, _, value)| self.viewed_by(value))
                .collect::<Origin>()
                .given_by(span, self.gives_any_place(signature));
        }
        if self.makes_raw_slice_view(callee) {
            return arguments
                .first()
                .map_or_else(Origin::none, |buffer| self.viewed_by(&buffer.expression));
        }
        if callee == "place" {
            return arguments
                .first()
                .map_or_else(Origin::none, |arena| self.viewed_by(&arena.expression));
        }
        self.unheld()
    }

    fn views_in_call(
        &self,
        call: &Expr,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Origin {
        if let Some(signature) = self.call_signature(span) {
            return participants(signature, arguments)
                .map(|(role, _, value)| match role {
                    Role::Abs if !self.is_scalar_value(value) => self.views_through(value),
                    Role::Abs | Role::Erg | Role::Dat | Role::Ins => self.views_in(value),
                })
                .collect::<Origin>()
                .given_by(span, self.gives_any_place(signature));
        }
        match (callee, self.resolved_type_name(call)) {
            ("Ok" | "Err", Some(result)) => self.views_in_payload(&result, callee, arguments),
            ("Ok" | "Err", None) => {
                arguments.iter().map(|argument| self.views_through(&argument.expression)).collect()
            }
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

    /// Whether `value` is a view by its type, as the payload of an `Option[abs T]` is.
    /// REQ-VIEW-0112
    pub(in crate::semantic) fn is_view_value(&self, value: &Expr) -> bool {
        self.resolved_type_name(value).is_some_and(|ty| ty.reference_role.is_some())
    }

    pub(in crate::semantic) fn is_scalar_value(&self, value: &Expr) -> bool {
        self.expression_type_name(value).is_some_and(|name| self.names_value_type(&name))
    }

    /// Whether a call of `callee` is the intrinsic `raw_slice`, whose result is an `abs` view of
    /// its buffer argument; a verb the program declares under that name is an ordinary call.
    pub(super) fn makes_raw_slice_view(&self, callee: &str) -> bool {
        callee == "raw_slice" && !self.signatures.contains_key(callee)
    }

    /// The signature that the call at `span`, which was analysed, took: of a verb, a role method,
    /// a C function or the instance of a generic verb. `None` for an action of the language.
    pub(in crate::semantic) fn call_signature(&self, span: SourceSpan) -> Option<&VerbSignature> {
        self.call_signatures.get(&self.expression_cache_key(span))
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
            let viewed = match self.names_value_type(&parameter_type.name) {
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
