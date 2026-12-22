use super::state::Analyzer;
use crate::ast::Program;
use crate::semantic::expression_types::{ProgramTypes, TypeFault};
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

/// What the analysis of a program returns.
///
/// REQ-CG-0053: the records of what the nodes hand over name a node by its
/// owner and its identity, so they come together with the program whose nodes
/// they name: the one the analysis judged, after the rewrites it makes before
/// it judges. A later phase reads the two together.
///
/// The three parts are read and never replaced from outside the compiler: the
/// records name the nodes of this program by the places of its owners, so
/// another program, or this one with a declaration moved, would give them
/// other nodes, and a record is written once (REQ-CG-0050).
#[derive(Clone, Debug)]
pub struct Analysis {
    /// The program that was judged: the program given to the analysis after
    /// the rewrites of the analysis, which add nodes to its bodies.
    pub(crate) program: Program,
    /// The facts of the analysis that are recorded by source span, binding
    /// and name.
    pub(crate) model: SemanticModel,
    /// What the nodes of `program` hand over (REQ-CG-0050), by owner and
    /// identity.
    pub(crate) types: ProgramTypes,
}

impl Analysis {
    /// REQ-CG-0053: the program that was judged, whose nodes the records
    /// name.
    pub fn program(&self) -> &Program {
        &self.program
    }

    /// The facts of the analysis that are recorded by source span, binding
    /// and name.
    pub fn model(&self) -> &SemanticModel {
        &self.model
    }

    /// REQ-CG-0053: what the nodes of [`Analysis::program`] hand over, by
    /// owner and identity.
    pub fn types(&self) -> &ProgramTypes {
        &self.types
    }

    /// The facts of the analysis alone, for a caller that reads no record.
    pub fn into_model(self) -> SemanticModel {
        self.model
    }

    /// REQ-CG-0049, REQ-CG-0050, REQ-CG-0053, REQ-CG-0054: the records that
    /// break a rule, of a node of the program or of an owner of it.
    pub fn type_faults(&self) -> Vec<TypeFault> {
        self.types.faults(&self.program)
    }
}

/// Analyzes a parsed program that has no compilation plan. Its types are
/// resolved against the program's own declarations first (ADR-0108).
pub fn analyze(program: &Program) -> Result<SemanticModel, SemanticError> {
    analyze_program(program).map(Analysis::into_model)
}

/// [`analyze`], returning the program that was judged and the records of its
/// nodes together with the model (REQ-CG-0053).
pub fn analyze_program(program: &Program) -> Result<Analysis, SemanticError> {
    let mut resolved = program.clone();
    crate::modules::DeclarationRegistry::resolve_standalone(&mut resolved);
    analyze_resolved(&resolved)
}

/// Analyzes a program whose types a compilation plan already annotated.
pub(crate) fn analyze_resolved(program: &Program) -> Result<Analysis, SemanticError> {
    analyze_decided(program, &ReceiverDecisions::default())
}

/// [`analyze_resolved`] of a program whose calls `name(self: ROLE x, ...)` mean what `decisions`
/// say.
pub(crate) fn analyze_decided(
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<Analysis, SemanticError> {
    analyze_with(Analyzer::new(), program, decisions)
}

/// [`analyze_decided`] of the verbs and the instances of generic verbs of a program that was
/// accepted.
pub(crate) fn analyze_accepted(
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<Analysis, SemanticError> {
    analyze_with(Analyzer { accepted: true, ..Analyzer::new() }, program, decisions)
}

/// REQ-CG-0053: judges `program` after the rewrites of the analysis and
/// returns that rewritten program with what was recorded about its nodes.
fn analyze_with(
    mut analyzer: Analyzer,
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<Analysis, SemanticError> {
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
    Ok(Analysis { program: normalized, model, types: ProgramTypes::default() })
}
