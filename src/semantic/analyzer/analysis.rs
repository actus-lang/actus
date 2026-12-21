use super::state::Analyzer;
use crate::ast::Program;
use crate::semantic::methods::ReceiverDecisions;

pub(crate) fn validate_bounded_recursion(
    program: &Program,
) -> Result<(), super::errors::SemanticError> {
    Analyzer::new().validate_bounded_recursion(program)
}

pub(crate) fn validate_stack_limit_recursion(
    program: &Program,
) -> Result<(), super::errors::SemanticError> {
    Analyzer::new().validate_stack_limit_recursion(program)
}

pub(crate) fn validate_stack_limit_native_claims(
    program: &Program,
) -> Result<(), super::errors::SemanticError> {
    Analyzer::new().validate_stack_limit_native_claims(program)
}

pub(crate) fn validate_stack_limit_dynamic_dispatch(
    program: &Program,
) -> Result<(), super::errors::SemanticError> {
    Analyzer::new().validate_stack_limit_dynamic_dispatch(program)
}

use super::errors::SemanticError;
use super::model::SemanticModel;
/// Analyzes a parsed program that has no compilation plan. Its types are
/// resolved against the program's own declarations first (ADR-0108).
pub fn analyze(program: &Program) -> Result<SemanticModel, SemanticError> {
    let mut resolved = program.clone();
    crate::modules::DeclarationRegistry::resolve_standalone(&mut resolved);
    analyze_resolved(&resolved)
}

/// Analyzes a program whose types a compilation plan already annotated.
pub(crate) fn analyze_resolved(program: &Program) -> Result<SemanticModel, SemanticError> {
    analyze_decided(program, &ReceiverDecisions::default())
}

/// [`analyze_resolved`] of a program whose calls `name(self: ROLE x, ...)` mean what `decisions`
/// say.
pub(crate) fn analyze_decided(
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<SemanticModel, SemanticError> {
    analyze_with(Analyzer::new(), program, decisions)
}

/// [`analyze_decided`] of the verbs and the instances of generic verbs of a program that was
/// accepted.
pub(crate) fn analyze_accepted(
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<SemanticModel, SemanticError> {
    analyze_with(Analyzer { accepted: true, ..Analyzer::new() }, program, decisions)
}

fn analyze_with(
    mut analyzer: Analyzer,
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<SemanticModel, SemanticError> {
    crate::semantic::report_dotted_calls(program)?;
    let normalized = crate::semantic::normalize_generated_locals(program);
    normalized.assert_node_identities("after the rewriting before analysis");
    crate::semantic::assert_distinct_places(&normalized);
    analyzer.receiver_decisions = decisions.clone();
    let model = analyzer.analyze(&normalized)?;
    // A `?` that no rule above rejected and that is not a statement of its
    // own would not return early when lowered (bug #130).
    if let Some((span, place)) = crate::semantic::misplaced_try(&normalized) {
        return Err(SemanticError {
            kind: super::errors::SemanticErrorKind::MisplacedTry(place),
            span,
        });
    }
    Ok(model)
}
