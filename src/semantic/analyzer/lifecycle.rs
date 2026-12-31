use super::super::errors::SemanticError;
use super::Analyzer;
use std::collections::BTreeMap;

use crate::ast::{HeldType, Holding, OwnerId, Program};
use crate::lexer::SourceSpan;
use crate::semantic::enums::constructors::ConstructedTypes;
use crate::semantic::implied_releases::ShortForms;
use crate::semantic::resolutions::{CallableId, DeclaredCallees, ProgramResolutions};
use crate::semantic::structs::reject_types_of_one_name;
use crate::semantic::types::canonical_type_name;

/// What the analysis of an accepted program found.
pub(super) struct Judgement {
    pub(super) model: super::super::model::SemanticModel,
    pub(super) types: crate::semantic::expression_types::ProgramTypes,
    /// What the calls and the variants name (REQ-CG-0090, REQ-CG-0092).
    pub(super) resolutions: ProgramResolutions,
    /// Which body each owner is (REQ-CG-0089).
    pub(super) bodies: BTreeMap<OwnerId, CallableId>,
    pub(super) callees: DeclaredCallees,
    /// The arguments whose omitted role is `ins` (REQ-OWN-0133).
    pub(super) inferred_loans: crate::semantic::calls::InferredLoans,
    /// The types of the constructors that name none (REQ-TYPE-0094).
    pub(super) constructed_types: ConstructedTypes,
}

/// What an analysis found that the program has to write before it is judged for good.
pub(super) struct Unwritten {
    /// What the short forms of the conditionals mean (REQ-OWN-0111).
    pub(super) short_forms: ShortForms,
    /// The types of the constructors whose payload observes what a conditional chooses
    /// (REQ-VIEW-0109).
    pub(super) observing_constructors: ConstructedTypes,
}

impl Analyzer {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Analyses `program` and returns its model, or the first fault, together with what the
    /// analysis found up to there that is to be written.
    pub(super) fn analyze(
        mut self,
        program: &Program,
    ) -> (Result<Judgement, SemanticError>, Unwritten) {
        let judged = self.judge(program);
        let mut observing_constructors = std::mem::take(&mut self.observing_constructors);
        observing_constructors.retain(|_, constructors| !constructors.is_empty());
        let short_forms = std::mem::take(&mut self.short_forms);
        let unwritten = Unwritten { short_forms, observing_constructors };
        (judged.and_then(|()| self.finish()), unwritten)
    }

    /// Runs every check of `program` up to the first fault.
    fn judge(&mut self, program: &Program) -> Result<(), SemanticError> {
        self.register_enums(program)?;
        reject_types_of_one_name(program)?;
        self.register_roles(program)?;
        self.register_constants(program)?;
        self.validate_pack_declarations(program)?;
        self.validate_serialization_declarations(program)?;
        self.register_structs(program)?;
        self.validate_enum_declarations()?;
        self.validate_repr_declarations()?;
        self.validate_role_declarations()?;
        self.validate_performances(program)?;
        self.validate_copy_declarations()?;
        self.validate_recursive_types()?;
        self.register_declarations(program)?;
        self.collect_dynamic_roles(program);
        self.validate_method_declarations(program)?;
        self.analyze_verbs(program)?;
        self.model.unit_facts = self.unit_facts(program);
        Ok(())
    }

    /// The model of a program that `judge` accepted, after the checks of the whole program.
    fn finish(mut self) -> Result<Judgement, SemanticError> {
        self.record_zeroed_arguments();
        let (types, resolutions, bodies) = std::mem::take(&mut self.recording).into_kept();
        let callees = std::mem::take(&mut self.callees);
        let inferred_loans = std::mem::take(&mut self.inferred_loans);
        let constructed_types = std::mem::take(&mut self.constructed_types);
        let model = self.finalize_model();
        crate::semantic::check_program([&model.unit_facts])?;
        crate::semantic::check_stack_claims(&model.unit_facts)?;
        crate::semantic::reject_zeroed_instances(std::iter::once(&model))?;
        #[cfg(debug_assertions)]
        model.assert_history_agrees();
        Ok(Judgement {
            model,
            types,
            resolutions,
            bodies,
            callees,
            inferred_loans,
            constructed_types,
        })
    }

    fn finalize_model(mut self) -> super::super::model::SemanticModel {
        self.keep_arena_provenance();
        self.model.generic_instances = self.generic_instances.into_instances();
        self.model.written_verbs = std::mem::take(&mut self.written_verbs);
        let contracts = self.drop_contracts.keys().map(|ty| {
            let owned = HeldType { ty: *ty, holding: Holding::Owned };
            canonical_type_name(&owned.type_name(SourceSpan { start: 0, end: 0 }))
        });
        self.model.drop_types = contracts.collect();
        self.model.drop_types.sort();
        self.model.binding_type_names = self.binding_type_names.clone();
        self.model
    }

    /// Moves the arenas of the bindings of the verb that was judged into the model, so the next
    /// verb starts with its own bindings only.
    pub(super) fn keep_arena_provenance(&mut self) {
        self.model.arena_provenance.append(&mut self.binding_arena_provenance);
    }
}
