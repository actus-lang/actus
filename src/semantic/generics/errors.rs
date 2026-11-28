use crate::lexer::SourceSpan;

use crate::semantic::errors::{SemanticError, SemanticErrorKind};

pub(in crate::semantic) fn arity_error(
    name: &str,
    expected: usize,
    found: usize,
    span: SourceSpan,
) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::GenericArityMismatch { name: name.to_owned(), expected, found },
        span,
    }
}

/// Span from the first to the last of `arguments`, or `fallback` when there
/// are none: the part of a call that a type argument error points at.
pub(in crate::semantic) fn type_arguments_span(
    arguments: &[crate::ast::TypeName],
    fallback: SourceSpan,
) -> SourceSpan {
    match (arguments.first(), arguments.last()) {
        (Some(first), Some(last)) => SourceSpan::new(first.span.start, last.span.end),
        _ => fallback,
    }
}
