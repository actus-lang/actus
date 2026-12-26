use std::collections::BTreeSet;

use crate::ast::{
    Argument, CaseBranch, DeclarationIdentity, EnumPayload, Expr, HeldType, LiteralPattern,
    Pattern, Role, TypeName, VariantPayload,
};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::analyzer::cast_literal_fits;
use super::super::calls::VerbSignature;
use super::super::enums::payload_slots;
use super::super::errors::{SemanticError, SemanticErrorKind, SilentGuard};
use super::super::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use super::diagnostics::{
    declared_payload_shape, duplicate_pattern, is_wildcard, non_exhaustive, pattern_name,
    pattern_span, pattern_type_mismatch, unreachable_pattern, variant_key, void_slot_pattern,
    written_payload_shape,
};
use super::subjects::Subject;

/// Whether an arm without a guard matches every value with `_`.
fn has_unguarded_wildcard(branches: &[CaseBranch]) -> bool {
    branches.iter().any(|branch| is_wildcard(&branch.pattern) && branch.guard.is_none())
}

/// Rejects an unguarded `_` that follows unguarded arms naming every value in
/// `values`: it can never match (`E1046`, at the `_`). `name` gives the value
/// a pattern names. A `_` placed before the last value is left to the order
/// check of the arms, which rejects the arms behind it.
fn reject_redundant_wildcard(
    branches: &[CaseBranch],
    values: &[String],
    name: impl Fn(&Pattern) -> Option<String>,
) -> Result<(), SemanticError> {
    let mut named = BTreeSet::new();
    for branch in branches.iter().filter(|branch| branch.guard.is_none()) {
        if is_wildcard(&branch.pattern) {
            if !values.is_empty() && values.iter().all(|value| named.contains(value)) {
                let span = pattern_span(&branch.pattern);
                return Err(unreachable_pattern(pattern_name(&branch.pattern), span));
            }
            return Ok(());
        }
        named.extend(name(&branch.pattern));
    }
    Ok(())
}

/// `Bool` is exhaustive when unguarded `true` and `false` arms are both
/// present; otherwise an unguarded `_` is required, and the message names the
/// missing values when there is none.
fn validate_bool_coverage(branches: &[CaseBranch], span: SourceSpan) -> Result<(), SemanticError> {
    let values = ["true".to_owned(), "false".to_owned()];
    let name = |pattern: &Pattern| match pattern {
        Pattern::Literal { value: LiteralPattern::Bool(value), .. } => Some(value.to_string()),
        _ => None,
    };
    reject_redundant_wildcard(branches, &values, name)?;
    if has_unguarded_wildcard(branches) {
        return Ok(());
    }
    let covered = branches
        .iter()
        .filter(|branch| branch.guard.is_none())
        .filter_map(|branch| name(&branch.pattern))
        .collect::<BTreeSet<_>>();
    let missing = values.into_iter().filter(|value| !covered.contains(value)).collect::<Vec<_>>();
    if missing.is_empty() { Ok(()) } else { Err(non_exhaustive("Bool", missing, span)) }
}

/// REQ-OWN-0126: a guard answers with a `Bool`. One with a part that leaves the verb or the loop
/// on every path gives no answer.
fn reject_silent_guard(guard: &Expr) -> Result<(), SemanticError> {
    let Some(part) = guard.leaving_part() else { return Ok(()) };
    let construct = if matches!(part, Expr::If { .. }) { "if" } else { "case" };
    Err(SemanticError {
        kind: SemanticErrorKind::GuardNeverAnswers(SilentGuard { construct }),
        span: crate::semantic::analyzer::expression_span(part),
    })
}

impl Analyzer {
    /// REQ-TYPE-0001: the guard must have type `Bool`. REQ-OWN-0012: the binding states are
    /// restored after the guard, whatever its result.
    /// REQ-OWN-0011, BUG-0287: the guard is analysed under a watch, and a guard that handed over,
    /// released or changed a participant held outside it is rejected before anything that
    /// follows from the change is reported. What the restore undoes is therefore only what the
    /// guard observed.
    pub(super) fn validate_case_guard(
        &mut self,
        guard: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let state = self.snapshot_binding_states();
        let guard_end = Transition::new(
            OwnershipEventKind::Restored,
            OwnershipCause::Guard,
            end_of(crate::semantic::analyzer::expression_span(guard)),
        );
        self.validate_guard_access(guard)?;
        let outer = self.begin_guard_watch();
        let judged = self.visit_consumed_expression(guard);
        self.end_guard_watch(outer)?;
        judged?;
        reject_silent_guard(guard)?;
        self.restore_binding_states(&state, &guard_end);
        if !self.type_of(guard).is_some_and(HeldType::is_bool) {
            let found = self.found_name(guard);
            return Err(SemanticError {
                kind: SemanticErrorKind::GuardTypeMismatch { found },
                span,
            });
        }
        Ok(())
    }

    /// REQ-OWN-0011, REQ-VIEW-0008: a guard reads bindings only and cannot move or change one.
    /// This is the judgement of the forms that are written as the guard and as the operands of
    /// its operators; what the guard does at any depth is judged by the watch of
    /// `validate_case_guard`. A constructor without a payload, such as `Mode.Idle`, names a value and is accepted; one
    /// with a payload is rejected (BUG-0166). A dotted call in a guard was reported with `E1152`
    /// before the analysis (REQ-TYPE-0016).
    fn validate_guard_access(&self, expression: &Expr) -> Result<(), SemanticError> {
        match expression {
            Expr::Identifier { name, span, .. } => {
                let Some(index) = self.participant(name, *span)? else { return Ok(()) };
                if self.model.bindings[index].ownership.is_live() {
                    Ok(())
                } else {
                    Err(SemanticError {
                        kind: SemanticErrorKind::InvalidGuardAccess { name: name.clone() },
                        span: *span,
                    })
                }
            }
            Expr::FieldAccess { object, field, span, .. } => {
                self.validate_field_access(object, field, *span)?;
                self.ensure_field_access_readable(object, field, *span)
            }
            Expr::Grouping { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Cast { expression, .. } => self.validate_guard_access(expression),
            Expr::Binary { left, right, .. } => self.validate_binary_guard_access(left, right),
            Expr::Call { callee, arguments, span, .. } => {
                self.validate_guard_call(callee, arguments, *span)
            }
            // A constructor with a payload takes its payload over, which a
            // guard rejects; one without a payload names a value and reads no
            // binding, like a literal.
            Expr::Constructor { variant, arguments, span, .. } if !arguments.is_empty() => {
                Err(self.invalid_guard_access(variant, *span))
            }
            Expr::Constructor { .. } => Ok(()),
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::BufferLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => Ok(()),
            Expr::StructLit { name, span, .. } => Err(self.invalid_guard_access(name, *span)),
            Expr::Index { span, .. } => Err(self.invalid_guard_access("index", *span)),
            Expr::Case { span, .. } => Err(self.invalid_guard_access("case", *span)),
            Expr::If { span, .. } => Err(self.invalid_guard_access("if", *span)),
        }
    }

    /// Accepts a guard call when the callee takes every participant that is held outside the guard
    /// with `abs`, so the call reads and cannot move or change one. A number or a `Bool` that is
    /// handed over by value is no participant, and an owner that the guard makes itself is lost by
    /// nobody outside it.
    /// A call `name(self: ROLE x, ...)` that resolves to a role method is
    /// checked against that method's parameters, as the plain verb is.
    /// REQ-OWN-0011, REQ-VIEW-0008.
    fn validate_guard_call(
        &self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let verb = self.call_signature_name(callee).and_then(|name| self.signatures.get(&name));
        let method = self.receiver_method_signature(callee, arguments, span);
        let Some(signature) = method.as_ref().or(verb) else {
            return Ok(());
        };
        if !signature.params.iter().all(|taken| self.guard_may_give(signature, taken, arguments)) {
            return Err(self.invalid_guard_access(callee, span));
        }
        for (place, argument) in arguments.iter().enumerate() {
            let taken = signature.parameter_of(place, argument);
            let handed = taken.is_some_and(|(_, role, _)| matches!(role, Role::Erg | Role::Dat));
            match self.fresh_owner_in(&argument.expression).filter(|_| handed) {
                // What a value that the guard builds takes is judged by the watch, as everywhere
                // below the forms that are written as the guard.
                Some(Expr::StructLit { .. } | Expr::Constructor { .. }) => {}
                Some(made) => self.validate_guard_access(made)?,
                None => self.validate_guard_access(&argument.expression)?,
            }
        }
        Ok(())
    }

    /// Whether a guard may give what the parameter `taken` of `signature` takes: a participant
    /// that is observed, a number or a `Bool` by value, or an owner that one of `arguments` makes.
    /// A type parameter is the type of its argument.
    /// REQ-OWN-0011
    fn guard_may_give(
        &self,
        signature: &VerbSignature,
        taken: &(String, Role, TypeName),
        arguments: &[Argument],
    ) -> bool {
        let (name, role, declared) = taken;
        match role {
            Role::Abs => return true,
            Role::Ins => return false,
            Role::Erg | Role::Dat => {}
        }
        let is_type_parameter =
            signature.generic_parameters.iter().any(|known| known.name == declared.name);
        if !is_type_parameter && self.type_is_scalar(declared) {
            return true;
        }
        let given = arguments.iter().enumerate().find(|(place, argument)| {
            signature.parameter_of(*place, argument).is_some_and(|taken| taken.0 == *name)
        });
        given.is_some_and(|(_, Argument { expression, .. })| {
            let number = is_type_parameter
                && self
                    .offered_type_name(expression)
                    .is_some_and(|given| self.type_name_is_scalar(&given));
            number || self.fresh_owner_in(expression).is_some()
        })
    }

    /// The value that nothing holds when `expression` gives it or a part of it.
    fn fresh_owner_in<'e>(&self, expression: &'e Expr) -> Option<&'e Expr> {
        let mut made = expression.ungrouped();
        while let Expr::FieldAccess { object, .. } = made {
            made = object.ungrouped();
        }
        self.is_fresh_owned_value(made).then_some(made)
    }

    fn validate_binary_guard_access(&self, left: &Expr, right: &Expr) -> Result<(), SemanticError> {
        self.validate_guard_access(left)?;
        self.validate_guard_access(right)
    }

    fn invalid_guard_access(&self, name: &str, span: SourceSpan) -> SemanticError {
        SemanticError {
            kind: SemanticErrorKind::InvalidGuardAccess { name: name.to_owned() },
            span,
        }
    }

    pub(super) fn validate_pattern_coverage(
        &self,
        subject: &Subject<'_>,
        branches: &[CaseBranch],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(asked) = self.subject_enum(subject) else {
            let subject_type = subject.name_or("value");
            if subject_type == "Bool" {
                return validate_bool_coverage(branches, span);
            }
            if has_unguarded_wildcard(branches) {
                return Ok(());
            }
            return Err(non_exhaustive(&subject_type, vec!["_".to_owned()], span));
        };
        let enum_name = asked.name.as_str();
        let variants =
            asked.variants.iter().map(|variant| variant.name.clone()).collect::<Vec<_>>();
        reject_redundant_wildcard(branches, &variants, |pattern| variant_key(pattern, enum_name))?;
        if has_unguarded_wildcard(branches) {
            return Ok(());
        }
        self.validate_variant_names(enum_name, branches)?;
        let covered = branches
            .iter()
            .filter(|branch| branch.guard.is_none())
            .filter_map(|branch| variant_key(&branch.pattern, enum_name))
            .collect::<BTreeSet<_>>();
        let missing =
            variants.into_iter().filter(|variant| !covered.contains(variant)).collect::<Vec<_>>();
        if missing.is_empty() { Ok(()) } else { Err(non_exhaustive(enum_name, missing, span)) }
    }

    /// Rejects the first variant pattern of `enum_name` that names no variant
    /// of it, so a misspelt variant is not reported as a missing one.
    fn validate_variant_names(
        &self,
        enum_name: &str,
        branches: &[CaseBranch],
    ) -> Result<(), SemanticError> {
        for branch in branches {
            let Some(variant) = variant_key(&branch.pattern, enum_name) else { continue };
            if !self.enum_types[enum_name].variants.iter().any(|item| item.name == variant) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::UnknownEnumVariant {
                        enum_name: enum_name.to_owned(),
                        variant,
                    },
                    span: super::diagnostics::pattern_span(&branch.pattern),
                });
            }
        }
        Ok(())
    }

    pub(super) fn validate_pattern(
        &mut self,
        pattern: &Pattern,
        subject: &Subject<'_>,
    ) -> Result<(), SemanticError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(()),
            Pattern::Literal { value, span, .. } => {
                self.validate_literal_pattern(value, &subject.name_or("unknown"), *span)
            }
            Pattern::Variant { enum_name, variant, payload, span, id, .. } => {
                let asked = self.subject_enum(subject).filter(|asked| asked.name == *enum_name);
                let Some(definition) = asked else {
                    return Err(self.other_enum_pattern(subject, enum_name, *span));
                };
                let Some(candidate) = definition.variants.iter().find(|item| item.name == *variant)
                else {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::UnknownEnumVariant {
                            enum_name: enum_name.to_owned(),
                            variant: variant.clone(),
                        },
                        span: *span,
                    });
                };
                let declared = candidate.payload.clone();
                let given = subject.type_name.as_ref();
                let holds = self.payload_slots_hold(enum_name, &declared, given)?;
                let stood_for = self.validate_variant_payload(
                    (enum_name, variant),
                    (declared, &holds),
                    payload,
                    *span,
                )?;
                self.record_written_slots(*id, stood_for);
                Ok(())
            }
        }
    }

    /// The fault of a pattern of the enum `enum_name` for a subject of another type. A subject
    /// whose type is a type parameter with the name of the enum is named with its declaration.
    /// REQ-TYPE-0081
    fn other_enum_pattern(
        &self,
        subject: &Subject<'_>,
        enum_name: &str,
        span: SourceSpan,
    ) -> SemanticError {
        let same_name = subject.type_name.as_ref().filter(|found| found.name == enum_name);
        let owner = same_name.and_then(TypeName::resolved_identity);
        let owner = owner.and_then(DeclarationIdentity::parameter_owner);
        let subject_type = subject.name_or("unknown");
        let expected = owner.map_or(subject_type.clone(), |owner| format!("{owner}::{enum_name}"));
        pattern_type_mismatch(&expected, enum_name, span)
    }

    /// REQ-TYPE-0072: a literal pattern whose suffix names another type than the subject has is
    /// `E1048`, as one that the type of the subject does not hold.
    fn validate_literal_pattern(
        &self,
        pattern: &LiteralPattern,
        subject_type: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let (found, fits) = match pattern {
            LiteralPattern::Integer { suffix: Some(suffix), .. } if suffix != subject_type => {
                (suffix.clone(), false)
            }
            LiteralPattern::Integer { value: literal, suffix } => {
                // The parser keeps the sign of a negative literal pattern in the text.
                let (digits, negative) = literal
                    .strip_prefix('-')
                    .map_or((literal.as_str(), false), |rest| (rest, true));
                // A literal of the type of the subject is outside its range, so it is named whole.
                let found = suffix.as_ref().map(|suffix| format!("{literal}{suffix}"));
                (
                    found.unwrap_or_else(|| "Int".to_owned()),
                    cast_literal_fits(digits, negative, subject_type),
                )
            }
            LiteralPattern::Bool(_) => ("Bool".to_owned(), subject_type == "Bool"),
        };
        if fits { Ok(()) } else { Err(pattern_type_mismatch(subject_type, &found, span)) }
    }

    /// REQ-TYPE-0058: a pattern writes one sub-pattern for each payload slot that holds
    /// something and none for a slot of the type `Void` (`holds` says of each declared slot
    /// whether it holds something): the ones without a name stand for those slots in order, and
    /// one that names a field for that field ([`payload_slots::slots_stood_for`]). Another
    /// number of sub-patterns is `E1041`, and the expected count is the number of slots that
    /// hold something. Empty parentheses write no sub-pattern, whether the variant declares
    /// its slots by place or by name; any other pattern of another shape than the declaration
    /// is `E1048`.
    /// REQ-DIAG-0032: a sub-pattern written for a `Void` slot is `E1141`, at the sub-pattern:
    /// a pattern has one when it names the slot, or writes a sub-pattern for every slot of the
    /// variant.
    /// REQ-CG-0057: an instance of a generic verb names the slot at each sub-pattern, also the
    /// place of a positional slot, which no program can write, and it keeps the sub-pattern
    /// that its verb writes for a slot of a type parameter where it gives `Void`.
    /// Returns the name of the slot that each sub-pattern stands for.
    fn validate_variant_payload(
        &self,
        (enum_name, variant): (&str, &str),
        (payload, holds): (EnumPayload, &[bool]),
        pattern: &VariantPayload,
        span: SourceSpan,
    ) -> Result<Vec<String>, SemanticError> {
        let declared = payload_slots::declared_slots(&payload);
        let slots = declared.iter().zip(holds).map(|((name, _), holds)| (name.as_str(), *holds));
        let slots = slots.collect::<Vec<_>>();
        let written = payload_slots::sub_patterns(pattern);
        let names = written.iter().map(|item| item.name).collect::<Vec<_>>();
        if !written_shape_fits(&payload, pattern, &slots) {
            return Err(pattern_type_mismatch(
                &declared_payload_shape(enum_name, variant, &payload, holds),
                &written_payload_shape(enum_name, variant, pattern),
                span,
            ));
        }
        let for_nothing = |stood_for: &[Option<usize>]| {
            let void = |place: &Option<usize>| place.is_some_and(|place| !slots[place].1);
            let at = stood_for.iter().position(void).filter(|_| !self.instance_gives_void)?;
            let slot = slots[stood_for[at]?].0;
            Some(void_slot_pattern((enum_name, variant), slot, written[at].span))
        };
        let stood_for = self.judged_slots(&names, &slots).map_err(|expected| {
            sub_pattern_count((enum_name, variant), expected, written.len(), span)
        })?;
        if let Some(fault) = for_nothing(&stood_for) {
            return Err(fault);
        }
        let mut seen = BTreeSet::new();
        let mut matched = Vec::with_capacity(written.len());
        for (item, place) in written.iter().zip(stood_for) {
            if let Some(name) = item.name.filter(|name| !seen.insert(*name)) {
                return Err(duplicate_pattern(name.to_owned(), item.span));
            }
            let Some(place) = place else {
                let (enum_name, variant) = (enum_name.to_owned(), variant.to_owned());
                let name = item.name.unwrap_or_default().to_owned();
                let kind = SemanticErrorKind::EnumVariantArgumentName { enum_name, variant, name };
                return Err(SemanticError { kind, span: item.span });
            };
            matched.push(slots[place].0.to_owned());
        }
        Ok(matched)
    }
}

/// The pattern at `span` writes `found` sub-patterns for a variant with `expected` slots that hold
/// something.
fn sub_pattern_count(
    (enum_name, variant): (&str, &str),
    expected: usize,
    found: usize,
    span: SourceSpan,
) -> SemanticError {
    let (enum_name, variant) = (enum_name.to_owned(), variant.to_owned());
    let kind = SemanticErrorKind::EnumVariantArgumentCount { enum_name, variant, expected, found };
    SemanticError { kind, span }
}

/// Whether the pattern `written` has the shape of the declared `payload`, whose slots are
/// `slots`. Empty parentheses write no sub-pattern for a variant with a payload of either
/// kind (REQ-TYPE-0058). Sub-patterns with names fit a variant with positional slots only when
/// each name is the place of a slot, as the instance of a generic verb writes them
/// (REQ-CG-0057); no program can write such a name.
fn written_shape_fits(
    payload: &EnumPayload,
    written: &VariantPayload,
    slots: &[(&str, bool)],
) -> bool {
    match (payload, written) {
        (EnumPayload::Unit, VariantPayload::Unit) => true,
        (EnumPayload::Tuple(_), VariantPayload::Positional(_))
        | (EnumPayload::Struct(_), VariantPayload::Named(_)) => true,
        (EnumPayload::Struct(_), VariantPayload::Positional(bindings)) => bindings.is_empty(),
        (EnumPayload::Tuple(_), VariantPayload::Named(items)) => {
            items.iter().all(|item| slots.iter().any(|(slot, _)| *slot == item.name))
        }
        _ => false,
    }
}
