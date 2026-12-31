//! The parts of a new value that no participant holds (ADR-0046, ADR-0125). The value ends with its
//! statement and is released there, with its contract, so nothing observes a part of it for longer.

use crate::ast::Expr;
use crate::parser::expression_span;

use super::values::{borrowed_value, branch_arms};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{
    PartObserver, SemanticError, SemanticErrorKind, UnheldObservation, UnheldPart,
};

impl Analyzer {
    /// Rejects `value`, which `observer` observes after the statement, when it or one of its arms is
    /// a part of a new value that has something to release or a contract that runs when it ends. The
    /// statement ends the whole value, and the part ends with it. A scalar is a value and no part
    /// that somebody observes, and a view that the new value holds observes another participant.
    /// REQ-VIEW-0127
    pub(super) fn reject_unheld_part(
        &self,
        value: &Expr,
        observer: PartObserver,
    ) -> Result<(), SemanticError> {
        let Some((observed, part)) = self.unheld_part_in(value) else { return Ok(()) };
        let observation = UnheldObservation { part, observer };
        Err(SemanticError {
            kind: SemanticErrorKind::PartOfUnheldValue(observation),
            span: expression_span(observed),
        })
    }

    /// Judges what the `abs` binding `binding_index` observes. The binding of a step ends with the
    /// statement, so it keeps the part for who observes the step.
    /// REQ-VIEW-0127
    pub(super) fn judge_observed_part(
        &mut self,
        value: &Expr,
        binding_index: usize,
    ) -> Result<(), SemanticError> {
        if !self.binding_is_generated(binding_index) {
            let name = self.model.bindings[binding_index].name.clone();
            return self.reject_unheld_part(value, PartObserver::Binding(name));
        }
        if let Some((_, part)) = self.unheld_part_in(value) {
            self.unheld_parts.insert(binding_index, part);
        }
        Ok(())
    }

    /// Whether `source` is a new value with something to release, which a step keeps, and `holder`
    /// is a binding of the program that lives in the same scope: the value ends with its statement
    /// and `holder` after it.
    /// REQ-VIEW-0127, REQ-OWN-0138
    pub(in crate::semantic) fn ends_with_statement(&self, source: usize, holder: usize) -> bool {
        self.steps_of_fresh_values.contains(&source)
            && !self.binding_is_generated(holder)
            && self.binding_scope_depth[&source] == self.binding_scope_depth[&holder]
            && self
                .binding_type_names
                .get(&source)
                .is_some_and(|whole| self.type_owns_released_resource(whole))
    }

    /// The first arm of `value` that is a part of a new value whose end releases something or runs a
    /// contract, and that part.
    /// REQ-VIEW-0127, REQ-CLEAN-0102
    fn unheld_part_in<'a>(&self, value: &'a Expr) -> Option<(&'a Expr, UnheldPart)> {
        let mut arms = Vec::new();
        branch_arms(borrowed_value(value), None, &mut arms);
        arms.into_iter().find_map(|(arm, _)| {
            let observed = borrowed_value(arm);
            if self.has_scalar_type(observed) || self.reads_view_field(observed) {
                return None;
            }
            let step = self.root_binding_index(observed);
            if let Some(part) = step.and_then(|step| self.unheld_parts.get(&step)) {
                return Some((observed, part.clone()));
            }
            let whole = self.unheld_whole(observed).filter(|_| !self.is_observed(observed))?;
            let part = UnheldPart { path: self.written_path(observed), whole: whole.to_string() };
            self.type_owns_released_resource(&whole).then_some((observed, part))
        })
    }
}
