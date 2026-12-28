use std::collections::BTreeSet;

use crate::ast::{
    CaseBranch, DeclarationIdentity, EnumPayload, LiteralPattern, Pattern, TypeName, VariantPayload,
};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::analyzer::cast_literal_fits;
use super::super::enums::payload_slots;
use super::super::errors::{SemanticError, SemanticErrorKind};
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

impl Analyzer {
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
                let declared = definition.variants.iter().position(|item| item.name == *variant);
                let Some(place) = declared else {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::UnknownEnumVariant {
                            enum_name: enum_name.to_owned(),
                            variant: variant.clone(),
                        },
                        span: *span,
                    });
                };
                let declared = definition.variants[place].payload.clone();
                let slots = payload_slots::declared_slots(&declared).into_iter();
                let names = slots.map(|(name, _)| name).collect::<Vec<_>>();
                let given = subject.type_name.as_ref();
                let holds = self.payload_slots_hold(enum_name, &declared, given)?;
                let stood_for = self.validate_variant_payload(
                    (enum_name, variant),
                    (declared, &holds),
                    payload,
                    *span,
                )?;
                let written = stood_for.iter().map(|slot| names[*slot].clone()).collect();
                self.record_written_slots(*id, written);
                let asked = given.and_then(|given| self.compared_type(given)).map(|held| held.ty);
                self.record_variant(*id, asked, place, stood_for);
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
    /// Returns the place of the slot that each sub-pattern stands for.
    fn validate_variant_payload(
        &self,
        (enum_name, variant): (&str, &str),
        (payload, holds): (EnumPayload, &[bool]),
        pattern: &VariantPayload,
        span: SourceSpan,
    ) -> Result<Vec<usize>, SemanticError> {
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
            matched.push(place);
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
