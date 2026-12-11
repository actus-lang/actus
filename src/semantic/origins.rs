//! What views observe (ADR-0046 2.3, ADR-0146): the participants whose places a view lies in.
//!
//! A value takes part in a view in two ways. `viewed_by` gives what a view of the value observes,
//! as `ref value` or an `abs` field that names it does. `views_in` gives what the views observe
//! that the value itself holds. Both are asked of a value after its analysis, and both give an
//! answer for every expression: whoever freezes an owner, judges what may be returned or decides
//! what a longer-lived place may hold reads them from here.

use std::collections::BTreeSet;

use crate::ast::{
    Argument, Block, CaseBody, EnumPayload, Expr, Param, ReturnAccess, Role, Stmt, StructFieldRole,
    TypeName,
};
use crate::lexer::SourceSpan;

use super::TypeSubstitution;
use super::analyzer::Analyzer;
use super::calls::VerbSignature;
use super::calls::shapes::expression_span;
use super::errors::{SemanticError, SemanticErrorKind};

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
}

/// The participants that a view, or every view of a value, observes. None for a literal.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Origin(BTreeSet<OriginRoot>);

impl Origin {
    pub(super) fn of(root: OriginRoot) -> Self {
        Self(BTreeSet::from([root]))
    }

    pub(super) fn none() -> Self {
        Self::default()
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = OriginRoot> + '_ {
        self.0.iter().copied()
    }

    pub(super) fn bindings(&self) -> Vec<usize> {
        self.roots()
            .filter_map(|root| match root {
                OriginRoot::Binding(index) => Some(index),
                _ => None,
            })
            .collect()
    }

    pub(super) fn with(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }

    /// The same participants, where `keeper` holds the values that nothing held.
    /// REQ-CLEAN-0082
    fn kept_by(self, keeper: usize) -> Self {
        let root = |root| match root {
            OriginRoot::Temporary(_) => OriginRoot::Binding(keeper),
            other => other,
        };
        Self(self.0.into_iter().map(root).collect())
    }
}

impl FromIterator<Origin> for Origin {
    fn from_iter<I: IntoIterator<Item = Origin>>(origins: I) -> Self {
        origins.into_iter().fold(Self::none(), Self::with)
    }
}

/// What the value of an `if` or a `case` observes and holds, the union over its arms, each read
/// while its own bindings are live.
#[derive(Clone, Debug, Default)]
pub(crate) struct ConditionalOrigin {
    viewed: Origin,
    held: Origin,
}

impl ConditionalOrigin {
    pub(super) fn with(self, other: Self) -> Self {
        Self { viewed: self.viewed.with(other.viewed), held: self.held.with(other.held) }
    }
}

impl Analyzer {
    /// REQ-VIEW-0102: what a view of `value` observes. A place, and a part of it, is the
    /// participant's that it starts from; the result of a verb or a role method declared `-> abs`,
    /// and of `raw_slice`, is a place of what the call observes (REQ-VIEW-0062, REQ-VIEW-0065,
    /// REQ-VIEW-0072); a conditional is a place of what any arm is (REQ-VIEW-0094); every other
    /// value is made where it is written, and nothing holds it.
    pub(super) fn viewed_by(&self, value: &Expr) -> Origin {
        match value {
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
            | Expr::Cast { .. } => Origin::none(),
            Expr::Identifier { name, span } => self.viewed_by_binding(name, *span),
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.viewed_by(expression)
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
    pub(super) fn views_in(&self, value: &Expr) -> Origin {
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
            Expr::Identifier { name, span } => self.views_in_binding(name, *span),
            Expr::FieldAccess { object: base, .. } | Expr::Index { target: base, .. } => {
                let holds = |ty: TypeName| self.type_holds_view(&ty);
                match self.resolved_type_name(value).is_none_or(holds) {
                    true => self.views_in(base),
                    false => Origin::none(),
                }
            }
            Expr::StructLit { .. } => self.views_in_literal(value),
            Expr::Constructor { enum_type, variant, arguments, .. } => {
                self.views_in_payload(enum_type, variant, arguments)
            }
            Expr::Call { .. } => self.views_in_call(value),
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
    fn unheld(&self) -> Origin {
        let depth = self.loop_boundaries.last().map_or(1, |boundary| boundary + 1);
        Origin::of(OriginRoot::Temporary(depth))
    }

    /// REQ-VIEW-0062: a view of an `abs` binding is a view of what the binding observes.
    fn viewed_by_binding(&self, name: &str, span: SourceSpan) -> Origin {
        let Some(index) = self.named_binding(name, span) else { return Origin::none() };
        match self.binding_origins.get(&index) {
            Some(origin) => origin.clone(),
            None => Origin::of(OriginRoot::Binding(index)),
        }
    }

    fn views_in_binding(&self, name: &str, span: SourceSpan) -> Origin {
        self.named_binding(name, span)
            .and_then(|index| self.binding_held_views.get(&index))
            .cloned()
            .unwrap_or_default()
    }

    /// The binding that `name` names; none for a constant, which is the same in every place.
    fn named_binding(&self, name: &str, span: SourceSpan) -> Option<usize> {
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
                .collect();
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

    fn views_in_call(&self, call: &Expr) -> Origin {
        let Expr::Call { callee, arguments, span, .. } = call else { return Origin::none() };
        if !self.resolved_type_name(call).is_some_and(|ty| self.type_holds_view(&ty)) {
            return Origin::none();
        }
        if let Some(signature) = self.call_signature(*span) {
            return participants(signature, arguments)
                .map(|(role, _, value)| match role {
                    Role::Abs if !self.is_scalar_value(value) => self.views_through(value),
                    _ => self.views_in(value),
                })
                .collect();
        }
        match (callee.as_str(), self.resolved_type_name(call)) {
            ("Ok" | "Err", Some(result)) => self.views_in_payload(&result, callee, arguments),
            // An action of the language holds what its participants hold.
            _ => arguments.iter().map(|argument| self.views_in(&argument.expression)).collect(),
        }
    }

    fn views_in_literal(&self, literal: &Expr) -> Origin {
        let Expr::StructLit { name, fields, resolved_type, .. } = literal else {
            return Origin::none();
        };
        let name = resolved_type.as_ref().map_or(name, |ty| &ty.name);
        fields
            .iter()
            .map(|field| {
                let views = self.struct_field(name, &field.name).is_some_and(|declared| {
                    matches!(declared.role, StructFieldRole::Abs | StructFieldRole::Ins)
                });
                if views { self.views_through(&field.value) } else { self.views_in(&field.value) }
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
                match self.payload_is_view(enum_type, variant, position, argument) {
                    true => self.views_through(value),
                    false => self.views_in(value),
                }
            })
            .collect()
    }

    fn payload_is_view(
        &self,
        enum_type: &TypeName,
        variant: &str,
        position: usize,
        argument: &Argument,
    ) -> bool {
        let Some(definition) = self.enum_types.get(&enum_type.name) else { return false };
        let declared = definition.variants.iter().find(|found| found.name == variant);
        let slot = match declared.map(|found| &found.payload) {
            Some(EnumPayload::Tuple(types)) => types.get(position),
            Some(EnumPayload::Struct(fields)) => {
                let named = fields.iter().find(|field| argument.name.as_ref() == Some(&field.name));
                named.map(|field| &field.ty)
            }
            Some(EnumPayload::Unit) | None => None,
        };
        let Some(slot) = slot else { return false };
        let parameters = &definition.generic_parameters;
        let substitution = TypeSubstitution::for_type(
            &enum_type.name,
            parameters,
            &enum_type.arguments,
            enum_type.span,
        );
        let slot = substitution.map_or_else(|_| slot.clone(), |given| given.apply(slot));
        slot.reference_role.is_some()
    }

    fn is_scalar_value(&self, value: &Expr) -> bool {
        self.expression_type_name(value).is_some_and(|name| self.names_value_type(&name))
    }

    /// Whether a call of `callee` is the intrinsic `raw_slice`, whose result is an `abs` view of
    /// its buffer argument; a verb the program declares under that name is an ordinary call.
    pub(super) fn makes_raw_slice_view(&self, callee: &str) -> bool {
        callee == "raw_slice" && !self.signatures.contains_key(callee)
    }

    /// The signature that the call at `span`, which was analysed, took: of a verb, a role method,
    /// a C function or the instance of a generic verb. `None` for an action of the language.
    pub(super) fn call_signature(&self, span: SourceSpan) -> Option<&VerbSignature> {
        self.call_signatures.get(&self.expression_cache_key(span))
    }
}

impl Analyzer {
    /// What the value of an arm observes and holds, asked while the bindings of the arm are live.
    /// An owner that the value names leaves the arm as the value, so nothing holds it.
    /// REQ-VIEW-0094, REQ-VIEW-0025
    fn arm_origin(&self, value: &Expr) -> ConditionalOrigin {
        let names_owner = value
            .place_root()
            .and_then(|root| self.named_binding(root, expression_span(value)))
            .is_some_and(|index| self.model.bindings[index].role != Role::Abs);
        let viewed = if names_owner { self.unheld() } else { self.viewed_by(value) };
        ConditionalOrigin { viewed, held: self.views_in(value) }
    }

    /// [`Analyzer::arm_origin`] of the value of `block`: its last expression, or the `if` in its
    /// place.
    pub(super) fn block_origin(&self, block: &Block) -> ConditionalOrigin {
        match block.statements.last() {
            Some(Stmt::Expression { expression, .. }) => self.arm_origin(expression),
            Some(Stmt::If { span, else_branch: Some(_), .. }) => self.conditional_origin(*span),
            _ => ConditionalOrigin::default(),
        }
    }

    pub(super) fn case_body_origin(&self, body: &CaseBody) -> ConditionalOrigin {
        match body {
            CaseBody::Expression(value) => self.arm_origin(value),
            CaseBody::Block(block) => self.block_origin(block),
        }
    }

    /// Keeps what the `if` or `case` at `span` observes and holds, the union over its arms.
    pub(super) fn record_conditional_origin(
        &mut self,
        span: SourceSpan,
        origin: ConditionalOrigin,
    ) {
        self.conditional_origins.insert(self.expression_cache_key(span), origin);
    }

    /// What the `if` or `case` at `span`, which was analysed, observes and holds.
    pub(super) fn conditional_origin(&self, span: SourceSpan) -> ConditionalOrigin {
        self.conditional_origins.get(&self.expression_cache_key(span)).cloned().unwrap_or_else(
            || panic!("internal compiler error: the conditional at {span:?} is not analysed"),
        )
    }
}

impl Analyzer {
    /// What a view of the parameter `parameter`, and the views that it holds, observe.
    /// REQ-VIEW-0058: an `abs self` receiver is the source. REQ-VIEW-0060: a scalar is not an origin.
    pub(super) fn record_parameter_origin(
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
    pub(super) fn record_view_origin(&mut self, index: usize, initializer: &Expr) -> Origin {
        let origin = self.viewed_by(initializer).kept_by(index);
        self.binding_origins.insert(index, origin.clone());
        origin
    }

    /// REQ-VIEW-0057, REQ-VIEW-0059: an `abs` return has exactly one non-scalar `abs` source parameter.
    /// REQ-VIEW-0061: two or more are rejected. REQ-VIEW-0064: a local or mixed origin is rejected.
    /// REQ-VIEW-0093: a view made by `raw_slice` is returned under the same rule.
    pub(super) fn validate_abs_return(&self, expression: &Expr) -> Result<(), SemanticError> {
        let error = |reason: &str| {
            let kind = SemanticErrorKind::InvalidAbsReturnOrigin { reason: reason.to_owned() };
            Err(SemanticError { kind, span: expression_span(expression) })
        };
        let [parameter] = self.view_sources.as_slice() else { return error(ONE_SOURCE) };
        let roots = self.viewed_by(expression).roots().collect::<Vec<_>>();
        match roots.as_slice() {
            [OriginRoot::Parameter(found)] if found == parameter => Ok(()),
            [OriginRoot::Parameter(_)] => {
                error("the returned view does not preserve its abs parameter origin")
            }
            [] | [OriginRoot::Binding(_) | OriginRoot::Temporary(_)] => {
                error("the returned view has no abs parameter origin")
            }
            [OriginRoot::Handed(_)] => error("the returned view has an unknown origin"),
            _ => error("the returned view has multiple origins"),
        }
    }
}

const ONE_SOURCE: &str = "an abs return requires exactly one non-scalar abs parameter";

/// Whether a view of an `abs` parameter of this type can be returned.
/// REQ-VIEW-0060
fn is_view_source(parameter_type: &TypeName) -> bool {
    !matches!(parameter_type.name.as_str(), "Int" | "Bool" | "String")
}

/// REQ-VIEW-0057, REQ-VIEW-0060: the instance of a generic verb that the call at `call` reaches
/// returns a view of its one `abs` parameter that is no scalar, like a verb that writes its types.
pub(super) fn validate_instance_view(
    signature: &VerbSignature,
    call: SourceSpan,
) -> Result<(), SemanticError> {
    let sources =
        signature.params.iter().filter(|(_, role, ty)| *role == Role::Abs && is_view_source(ty));
    if signature.return_access != Some(ReturnAccess::Abs) || sources.count() == 1 {
        return Ok(());
    }
    let kind = SemanticErrorKind::InvalidAbsReturnOrigin { reason: ONE_SOURCE.to_owned() };
    Err(SemanticError { kind, span: call })
}

/// The role, the type and the value of each participant of a call, as `signature` declares it.
fn participants<'a>(
    signature: &'a VerbSignature,
    arguments: &'a [Argument],
) -> impl Iterator<Item = (&'a Role, &'a TypeName, &'a Expr)> {
    arguments.iter().enumerate().filter_map(|(position, argument)| {
        let named = argument.name.as_ref();
        let (_, role, ty) = match named {
            Some(name) => signature.params.iter().find(|(declared, _, _)| declared == name),
            None => signature.params.get(position),
        }?;
        Some((role, ty, &argument.expression))
    })
}
