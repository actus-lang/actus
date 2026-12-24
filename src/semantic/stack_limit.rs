use super::errors::{SemanticError, SemanticErrorKind};
use crate::ast::{MetaAttribute, TopLevelDecl};
use crate::lexer::SourceSpan;

fn claims_stack_limit(metadata: &[MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, MetaAttribute::StackLimit(_)))
}

/// The span of the first declaration that carries `meta stack_limit`: the verb,
/// the external verb, or the method of a `perform` or a role.
fn first_stack_limit_span(program: &crate::ast::Program) -> Option<SourceSpan> {
    program.declarations.iter().find_map(|declaration| match declaration {
        TopLevelDecl::Verb(verb) => claims_stack_limit(&verb.metadata).then_some(verb.span),
        TopLevelDecl::ExternalVerb(verb) => claims_stack_limit(&verb.metadata).then_some(verb.span),
        TopLevelDecl::Perform(perform) => perform
            .methods
            .iter()
            .find(|method| claims_stack_limit(&method.metadata))
            .map(|method| method.span),
        TopLevelDecl::Role(role) => role
            .methods
            .iter()
            .find(|method| claims_stack_limit(&method.metadata))
            .map(|method| method.span),
        _ => None,
    })
}

/// The targets for which the LLVM backend compares the frames of the machine code with the limit
/// (ADR-0103, stage S3). No target has this proof yet, so none is in the table.
const LLVM_STACK_LIMIT_TARGETS: [&str; 0] = [];

/// Rejects `meta stack_limit` when the backend cannot prove it for the target.
/// The error points at the declaration that carries the contract.
/// REQ-EFF-0012
pub fn validate_stack_limit_backend_target(
    program: &crate::ast::Program,
    target: &crate::target::TargetSpec,
    backend: &str,
) -> Result<(), SemanticError> {
    let Some(span) = first_stack_limit_span(program) else {
        return Ok(());
    };
    let target_name = target.triple().to_string();
    let supported_target = LLVM_STACK_LIMIT_TARGETS.contains(&target_name.as_str());
    if backend == "llvm" && supported_target {
        return Ok(());
    }
    Err(SemanticError {
        kind: SemanticErrorKind::UnsupportedStackLimitTarget {
            backend: backend.to_owned(),
            target: target_name,
        },
        span,
    })
}
