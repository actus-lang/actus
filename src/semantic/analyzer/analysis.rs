use super::state::Analyzer;
use crate::ast::Program;
use crate::semantic::enums::constructors::write_constructed_types;
use crate::semantic::expression_types::{ProgramTypes, TypeFault};
use crate::semantic::implied_releases::{WrittenRelease, rejected_release, write_releases};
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

    /// REQ-CG-0054: the gate of the records. A program that the analysis
    /// accepts has a record for every node that has one, and the records
    /// agree with the forms of the nodes; anything else is a fault of the
    /// compiler, not of the program, and a build with debug assertions stops
    /// at it and names the owners, the rules and the nodes. Every test of the
    /// repository that analyses a program checks it this way.
    /// REQ-CG-0057: the instance of a generic verb is checked as every owner is. The one
    /// thing that differs is part of the rule itself (`TypeFaultKind::ValueExpected`): a
    /// node at which the verb, as it is written, hands over a value of a type parameter
    /// hands over nothing where the instance gives that parameter `Void`.
    pub(crate) fn assert_records_agree(&self) {
        if cfg!(debug_assertions) {
            let faults = self.type_faults();
            assert!(
                faults.is_empty(),
                "the records of what the nodes hand over break their rules (REQ-CG-0054):\n{}",
                self.described(&faults)
            );
        }
    }

    /// One line for each of `faults`: its owner, the rule that is broken and
    /// the node as the program holds it.
    fn described(&self, faults: &[TypeFault]) -> String {
        let mut lines = Vec::new();
        for fault in faults.iter().filter(|fault| fault.node.is_none()) {
            lines.push(format!("{}: {:?}", fault.owner, fault.kind));
        }
        for owner in self.program.owners() {
            let of_owner = |fault: &&TypeFault| fault.owner == owner.name;
            let of_owner = faults.iter().filter(of_owner).collect::<Vec<_>>();
            owner.for_each_node(|node| {
                for fault in of_owner.iter().filter(|fault| fault.node == Some(node.id())) {
                    let written = format!("{node:?}").chars().take(240).collect::<String>();
                    lines.push(format!("{}: {:?} of {written}", fault.owner, fault.kind));
                }
            });
        }
        lines.join("\n")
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

/// REQ-OWN-0113: the fault to report for `error`, which the analysis found in the program that
/// holds the statements `written`. `earlier` is the fault that it found before the last of
/// them were written, when it found one there. The same fault again is a fault of the program
/// in both of its forms and is reported as the program wrote it: it is the same when it says
/// the same of the same participant, at the same place or, where a rule points at the last
/// statement that ended an owner (REQ-OWN-0050), at a statement that was written. Any other
/// fault of a program that holds written statements came with them, and is the fault of a
/// `drop` that the short form means.
fn fault_of_the_judged_program(
    error: SemanticError,
    earlier: Option<SemanticError>,
    written: &[WrittenRelease],
) -> SemanticError {
    let at_written = |error: &SemanticError| written.iter().any(|entry| entry.span == error.span);
    match earlier {
        Some(earlier)
            if earlier.kind == error.kind && (earlier.span == error.span || at_written(&error)) =>
        {
            earlier
        }
        _ => rejected_release(error, written),
    }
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
    analyze_with(false, program, decisions)
}

/// [`analyze_decided`] of the verbs and the instances of generic verbs of a program that was
/// accepted.
pub(crate) fn analyze_accepted(
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<Analysis, SemanticError> {
    analyze_with(true, program, decisions)
}

/// REQ-CG-0053: judges `program` after the rewrites of the analysis and
/// returns that rewritten program with what was recorded about its nodes.
///
/// REQ-OWN-0112: a conditional in its short form (ADR-0153) is judged as its explicit form. The
/// analysis that finds a release that the short form means writes the `drop` statement into the
/// program and judges the program again; the model returned is the one of the program that
/// holds every such statement, and it lists them. REQ-OWN-0113: a fault that the analysis finds
/// only once the statements stand is the fault of one of them, and a fault that it finds after
/// a short form whose statements are not written yet is judged again once they stand
/// (`fault_of_the_judged_program`).
///
/// REQ-VIEW-0109: the payload of `Ok(if k > 0 { x } else { y })` observes what the conditional
/// chooses where the place gives the constructor a `Result` that holds a view. The analysis finds
/// that place, so it writes the type, and the program is rewritten and judged as one that names it.
/// A constructor is written once.
fn analyze_with(
    accepted: bool,
    program: &Program,
    decisions: &ReceiverDecisions,
) -> Result<Analysis, SemanticError> {
    crate::semantic::report_dotted_calls(program)?;
    let mut judged = crate::semantic::normalize_generated_locals(program);
    let mut written: Vec<WrittenRelease> = Vec::new();
    // The fault of the program as it stood before the statements written last.
    let mut earlier = None;
    let found = loop {
        judged.assert_node_identities("after the rewriting before analysis");
        crate::semantic::assert_distinct_places(&judged);
        let analyzer =
            Analyzer { accepted, receiver_decisions: decisions.clone(), ..Analyzer::new() };
        let (result, unwritten) = analyzer.analyze(&judged);
        if !unwritten.observing_constructors.is_empty() {
            write_constructed_types(&mut judged, &unwritten.observing_constructors);
            judged = crate::semantic::normalize_generated_locals(&judged);
            continue;
        }
        let short = unwritten.short_forms;
        earlier = match result {
            Ok(mut found) if short.is_empty() => {
                found.model.implied_releases =
                    written.into_iter().map(|entry| entry.release).collect();
                break found;
            }
            Ok(_) => None,
            Err(error) if short.is_empty() || earlier.is_some() => {
                return Err(fault_of_the_judged_program(error, earlier, &written));
            }
            Err(error) if written.is_empty() => Some(error),
            Err(error) => return Err(rejected_release(error, &written)),
        };
        let before = written.len();
        write_releases(&mut judged, &short, &mut written);
        // Every release names an arm of a conditional of the program that was judged.
        assert!(written.len() > before, "no arm for the releases {:?}", short);
    };
    // A `?` that no rule above rejected and that is not a statement of its
    // own would not return early when lowered (bug #130).
    if let Some((span, place)) = crate::semantic::misplaced_try(&judged) {
        return Err(SemanticError {
            kind: super::errors::SemanticErrorKind::MisplacedTry(place),
            span,
        });
    }
    crate::semantic::expression_types::write_literal_types(&mut judged, &found.types);
    crate::semantic::calls::write_inferred_loans(&mut judged, &found.inferred_loans);
    write_constructed_types(&mut judged, &found.constructed_types);
    let analysis = Analysis { program: judged, model: found.model, types: found.types };
    analysis.assert_records_agree();
    Ok(analysis)
}
