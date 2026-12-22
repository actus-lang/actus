use std::collections::BTreeSet;

use crate::ast::{CaseBranch, EnumPayload, Expr, LiteralPattern, Pattern, VariantPayload};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::analyzer::cast_literal_fits;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use super::diagnostics::{
    declared_payload_shape, duplicate_pattern, is_wildcard, non_exhaustive, pattern_name,
    pattern_span, pattern_type_mismatch, unreachable_pattern, variant_key, written_payload_shape,
};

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
        let found = self.expression_type_name(guard).unwrap_or_else(|| "unknown".to_owned());
        self.restore_binding_states(&state, &guard_end);
        if found != "Bool" {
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
                if self.is_const_generic_parameter(name) {
                    return Ok(());
                }
                let index = self.binding(name, *span)?;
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

    /// Accepts a guard call only when the callee takes nothing but `abs`
    /// parameters, so the call reads values and cannot move or change one.
    /// A call `name(self: ROLE x, ...)` that resolves to a role method is
    /// checked against that method's parameters, as the plain verb is.
    /// REQ-OWN-0011 (a guard call cannot transfer ownership), REQ-VIEW-0008.
    fn validate_guard_call(
        &self,
        callee: &str,
        arguments: &[crate::ast::Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let lookup = self.qualified_call_lookup_name(callee, span)?;
        let method = self.receiver_method_signature(callee, arguments, span);
        let Some(signature) = method.as_ref().or_else(|| self.signatures.get(&lookup)) else {
            return Ok(());
        };
        if signature.params.iter().any(|(_, role, _)| *role != crate::ast::Role::Abs) {
            return Err(self.invalid_guard_access(callee, span));
        }
        for argument in arguments {
            self.validate_guard_access(&argument.expression)?;
        }
        Ok(())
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
        subject: &Expr,
        branches: &[CaseBranch],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(enum_name) = self.expression_enum_type(subject) else {
            let subject_type =
                self.expression_type_name(subject).unwrap_or_else(|| "value".to_owned());
            if subject_type == "Bool" {
                return validate_bool_coverage(branches, span);
            }
            if has_unguarded_wildcard(branches) {
                return Ok(());
            }
            return Err(non_exhaustive(&subject_type, vec!["_".to_owned()], span));
        };
        let variants = self.enum_types[&enum_name]
            .variants
            .iter()
            .map(|variant| variant.name.clone())
            .collect::<Vec<_>>();
        reject_redundant_wildcard(branches, &variants, |pattern| variant_key(pattern, &enum_name))?;
        if has_unguarded_wildcard(branches) {
            return Ok(());
        }
        self.validate_variant_names(&enum_name, branches)?;
        let covered = branches
            .iter()
            .filter(|branch| branch.guard.is_none())
            .filter_map(|branch| variant_key(&branch.pattern, &enum_name))
            .collect::<BTreeSet<_>>();
        let missing =
            variants.into_iter().filter(|variant| !covered.contains(variant)).collect::<Vec<_>>();
        if missing.is_empty() { Ok(()) } else { Err(non_exhaustive(&enum_name, missing, span)) }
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
        &self,
        pattern: &Pattern,
        subject_type: &str,
        subject: &Expr,
    ) -> Result<(), SemanticError> {
        match pattern {
            Pattern::Wildcard { .. } => Ok(()),
            Pattern::Literal { value, span, .. } => {
                self.validate_literal_pattern(value, subject_type, *span)
            }
            Pattern::Variant { enum_name, variant, payload, span, .. } => {
                if self.expression_enum_type(subject).as_deref() != Some(enum_name) {
                    return Err(pattern_type_mismatch(subject_type, enum_name, *span));
                }
                let definition = &self.enum_types[enum_name];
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
                self.validate_variant_payload(
                    (enum_name, variant),
                    candidate.payload.clone(),
                    payload,
                    *span,
                )
            }
        }
    }

    fn validate_literal_pattern(
        &self,
        pattern: &LiteralPattern,
        subject_type: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let (pattern_type, fits) = match pattern {
            LiteralPattern::Integer(literal) => {
                // The parser keeps the sign of a negative literal pattern in the text.
                let (digits, negative) = literal
                    .strip_prefix('-')
                    .map_or((literal.as_str(), false), |rest| (rest, true));
                ("Int", cast_literal_fits(digits, negative, subject_type))
            }
            LiteralPattern::Bool(_) => ("Bool", subject_type == "Bool"),
        };
        if fits { Ok(()) } else { Err(pattern_type_mismatch(subject_type, pattern_type, span)) }
    }

    fn validate_variant_payload(
        &self,
        (enum_name, variant): (&str, &str),
        payload: EnumPayload,
        pattern: &VariantPayload,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match (&payload, pattern) {
            (EnumPayload::Unit, VariantPayload::Unit) => Ok(()),
            (EnumPayload::Tuple(types), VariantPayload::Positional(bindings)) => {
                self.validate_payload_count((enum_name, variant), types.len(), bindings.len(), span)
            }
            (EnumPayload::Struct(fields), VariantPayload::Named(patterns)) => {
                self.validate_named_payload((enum_name, variant), fields, patterns, span)
            }
            _ => Err(pattern_type_mismatch(
                &declared_payload_shape(enum_name, variant, &payload),
                &written_payload_shape(enum_name, variant, pattern),
                span,
            )),
        }
    }

    fn validate_payload_count(
        &self,
        (enum_name, variant): (&str, &str),
        expected: usize,
        found: usize,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if expected == found {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::EnumVariantArgumentCount {
                enum_name: enum_name.to_owned(),
                variant: variant.to_owned(),
                expected,
                found,
            },
            span,
        })
    }

    fn validate_named_payload(
        &self,
        (enum_name, variant): (&str, &str),
        fields: &[crate::ast::EnumField],
        patterns: &[crate::ast::NamedPattern],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_payload_count((enum_name, variant), fields.len(), patterns.len(), span)?;
        let mut names = BTreeSet::new();
        for item in patterns {
            if !names.insert(item.name.clone()) {
                return Err(duplicate_pattern(item.name.clone(), item.span));
            }
            if !fields.iter().any(|field| field.name == item.name) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::EnumVariantArgumentName {
                        enum_name: enum_name.to_owned(),
                        variant: variant.to_owned(),
                        name: item.name.clone(),
                    },
                    span: item.span,
                });
            }
        }
        Ok(())
    }
}
