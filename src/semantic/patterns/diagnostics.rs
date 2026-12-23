use crate::ast::{EnumPayload, LiteralPattern, Pattern, VariantPayload};
use crate::lexer::SourceSpan;

use crate::semantic::errors::{SemanticError, SemanticErrorKind};

pub(in crate::semantic) fn pattern_span(pattern: &Pattern) -> SourceSpan {
    match pattern {
        Pattern::Variant { span, .. }
        | Pattern::Literal { span, .. }
        | Pattern::Wildcard { span, .. } => *span,
    }
}

pub(in crate::semantic) fn pattern_name(pattern: &Pattern) -> String {
    match pattern {
        Pattern::Variant { enum_name, variant, .. } => format!("{enum_name}.{variant}"),
        Pattern::Literal { value, .. } => match value {
            LiteralPattern::Integer(value) => value.clone(),
            LiteralPattern::Bool(value) => value.to_string(),
        },
        Pattern::Wildcard { .. } => "_".to_owned(),
    }
}

/// REQ-TYPE-0026: the variant a pattern names of the enum spelled `enum_name`.
pub(in crate::semantic) fn variant_key(pattern: &Pattern, enum_name: &str) -> Option<String> {
    match pattern {
        Pattern::Variant { enum_name: found, variant, .. } if found == enum_name => {
            Some(variant.clone())
        }
        _ => None,
    }
}

pub(in crate::semantic) fn is_wildcard(pattern: &Pattern) -> bool {
    matches!(pattern, Pattern::Wildcard { .. })
}

pub(in crate::semantic) fn non_exhaustive(
    subject: &str,
    missing: Vec<String>,
    span: SourceSpan,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::NonExhaustiveMatch { subject: subject.to_owned(), missing },
        span,
    }
}

pub(in crate::semantic) fn unreachable_pattern(pattern: String, span: SourceSpan) -> SemanticError {
    SemanticError { kind: SemanticErrorKind::UnreachablePattern { pattern }, span }
}

pub(in crate::semantic) fn duplicate_pattern(pattern: String, span: SourceSpan) -> SemanticError {
    SemanticError { kind: SemanticErrorKind::DuplicatePattern { pattern }, span }
}

pub(in crate::semantic) fn pattern_type_mismatch(
    expected: &str,
    found: &str,
    span: SourceSpan,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::PatternTypeMismatch {
            expected: expected.to_owned(),
            found: found.to_owned(),
        },
        span,
    }
}

/// The pattern that matches a variant's declared payload, in source syntax:
/// `Shape.Dot`, `Shape.Circle(_)` or `Shape.Rect(width: _, height: _)`.
/// REQ-TYPE-0058: `holds` says of each payload slot whether it holds something; the pattern
/// writes a sub-pattern for those slots only.
pub(in crate::semantic) fn declared_payload_shape(
    enum_name: &str,
    variant: &str,
    payload: &EnumPayload,
    holds: &[bool],
) -> String {
    let slots: Vec<String> = match payload {
        EnumPayload::Unit => return format!("{enum_name}.{variant}"),
        EnumPayload::Tuple(types) => vec!["_".to_owned(); types.len()],
        EnumPayload::Struct(fields) => {
            fields.iter().map(|field| format!("{}: _", field.name)).collect()
        }
    };
    let written = slots.into_iter().zip(holds).filter_map(|(slot, holds)| holds.then_some(slot));
    format!("{enum_name}.{variant}({})", written.collect::<Vec<_>>().join(", "))
}

/// REQ-DIAG-0032: the fault of a sub-pattern written at `span` for the payload slot `slot`
/// of the type `Void` (E1141).
pub(in crate::semantic) fn void_slot_pattern(
    (enum_name, variant): (&str, &str),
    slot: &str,
    span: SourceSpan,
) -> SemanticError {
    let variant = format!("{enum_name}.{variant}");
    let fault = crate::semantic::VoidPlaceFault::SlotPattern { variant, slot: slot.to_owned() };
    SemanticError { kind: SemanticErrorKind::VoidPlace(fault), span }
}

/// The payload shape a pattern wrote, in the syntax of
/// [`declared_payload_shape`].
pub(in crate::semantic) fn written_payload_shape(
    enum_name: &str,
    variant: &str,
    payload: &VariantPayload,
) -> String {
    let arguments = match payload {
        VariantPayload::Unit => return format!("{enum_name}.{variant}"),
        VariantPayload::Positional(bindings) => vec!["_".to_owned(); bindings.len()],
        VariantPayload::Named(patterns) => {
            patterns.iter().map(|item| format!("{}: _", item.name)).collect()
        }
    };
    format!("{enum_name}.{variant}({})", arguments.join(", "))
}
