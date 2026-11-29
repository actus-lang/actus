use crate::ast::Program;
use crate::semantic::{
    ArgumentRoleFact, BorrowRecord, ConditionalFact, ExclusiveLoan, LiteralFact, ScopeCleanup,
    SemanticError, SemanticModel, analyze, filter_program_for_target_checked,
};
use crate::target::TargetSpec;

use super::bindings::{BindingFact, binding_facts};
use super::declarations::{DeclarationFact, declaration_facts};
use super::layouts::{PackFact, SerializationFact, pack_facts, serialization_facts};
use super::target_facts::TargetFacts;

/// The semantic facts of one parsed source file for one target.
///
/// Packs come from the target-filtered program; serializations and
/// declarations come from the program as written, so that declarations
/// excluded by a `target` attribute are still reported as inactive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticFacts {
    pub target: TargetFacts,
    pub bindings: Vec<BindingFact>,
    pub argument_roles: Vec<ArgumentRoleFact>,
    pub borrows: Vec<BorrowRecord>,
    pub loans: Vec<ExclusiveLoan>,
    pub cleanup: Vec<ScopeCleanup>,
    pub literals: Vec<LiteralFact>,
    pub conditionals: Vec<ConditionalFact>,
    pub packs: Vec<PackFact>,
    pub serializations: Vec<SerializationFact>,
    pub declarations: Vec<DeclarationFact>,
}

/// Why no facts exist for a program. Each variant keeps the error of the stage
/// that stopped, so a caller can report it or only note that facts are absent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FactsUnavailable {
    /// Filtering the program for the target failed.
    TargetFilter(SemanticError),
    /// The semantic analysis rejected the target-filtered program.
    Analysis(SemanticError),
}

impl SemanticFacts {
    /// Filters `program` for `target`, analyzes it and collects its facts.
    pub fn collect(program: &Program, target: &TargetSpec) -> Result<Self, FactsUnavailable> {
        let target_program = filter_program_for_target_checked(program, target)
            .map_err(FactsUnavailable::TargetFilter)?;
        let model = analyze(&target_program).map_err(FactsUnavailable::Analysis)?;
        Ok(Self::from_analysis(program, &target_program, &model, target))
    }

    /// Collects the facts of an analysis that already ran: `program` as
    /// written, `target_program` (its target-filtered form) and the `model`
    /// the analyzer recorded for it.
    pub fn from_analysis(
        program: &Program,
        target_program: &Program,
        model: &SemanticModel,
        target: &TargetSpec,
    ) -> Self {
        Self {
            target: TargetFacts::from_target(target),
            bindings: binding_facts(model),
            argument_roles: model.argument_roles.clone(),
            borrows: model.borrows.clone(),
            loans: model.exclusive_loans.clone(),
            cleanup: model.cleanup_plans.clone(),
            literals: model.literal_facts.clone(),
            conditionals: model.conditional_facts.clone(),
            packs: pack_facts(target_program),
            serializations: serialization_facts(program),
            declarations: declaration_facts(program, target),
        }
    }
}
