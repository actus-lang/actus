//! Which type performs which role: one performance of a role for a type, and one drop contract.

use crate::ast::{PerformDecl, TypeId, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{SemanticError, SemanticErrorKind};
use super::types::canonical_type_name;

/// Where a performance is written: the type as its unit names it, the module of the program that
/// holds a copy of the performance (`None` for a declaration of the program itself) and its span.
/// REQ-TYPE-0028
#[derive(Clone)]
pub(super) struct WrittenPerformance {
    pub(super) target: String,
    module: Option<String>,
    span: SourceSpan,
}

impl WrittenPerformance {
    fn of(perform: &PerformDecl) -> Self {
        Self {
            target: canonical_type_name(&perform.target),
            module: perform.provider_module.clone(),
            span: perform.span,
        }
    }

    /// Rejects the performance `second` of `role` for the type that this one performs it for. One
    /// declaration that is reached twice is one performance.
    /// REQ-TYPE-0028, REQ-CLEAN-0104
    fn reject_second(&self, second: Self, role: &str) -> Result<(), SemanticError> {
        if (&self.module, self.span) == (&second.module, second.span) {
            return Ok(());
        }
        // The program's own performance is the one reported when the other is a module's.
        let (first, second) = match (&self.module, &second.module) {
            (None, Some(_)) => (second, self.clone()),
            _ => (self.clone(), second),
        };
        let reported = if second.module.is_none() { second.span } else { first.span };
        let duplicate = crate::semantic::DuplicatePerformance {
            role: role.to_owned(),
            target: first.target,
            first_module: first.module,
            second_module: second.module,
            first_span: first.span,
        };
        let kind = SemanticErrorKind::DuplicatePerformance(Box::new(duplicate));
        Err(SemanticError { kind, span: reported })
    }
}

impl Analyzer {
    /// The type `target` as the performances of the program know it: the declaration that it names
    /// and what each of its type arguments holds. How the participant itself is held is no part of
    /// it.
    /// REQ-TYPE-0089
    pub(in crate::semantic) fn performer(&self, target: &TypeName) -> Option<TypeId> {
        self.compared_type(target).map(|held| held.ty)
    }

    /// REQ-TYPE-0028: a role is performed for a type once. A second performance of the same role
    /// (by identity) for the same type (by identity), in this file or in another module, would
    /// define the one action of that participant twice, so the dispatch would be ambiguous.
    pub(super) fn register_performance(
        &mut self,
        perform: &PerformDecl,
        role_name: &str,
    ) -> Result<(), SemanticError> {
        let Some(performer) = self.performer(&perform.target) else { return Ok(()) };
        let written = WrittenPerformance::of(perform);
        let key = (role_name.to_owned(), performer);
        match self.performances.get(&key) {
            Some(first) => first.reject_second(written, role_name),
            None => {
                self.performances.insert(key, written);
                Ok(())
            }
        }
    }

    /// REQ-CLEAN-0104: a type has one drop contract, since a second one would define the end of
    /// each of its owners twice.
    pub(super) fn register_drop_contract(
        &mut self,
        perform: &PerformDecl,
    ) -> Result<(), SemanticError> {
        let Some(performer) = self.performer(&perform.target) else { return Ok(()) };
        let written = WrittenPerformance::of(perform);
        match self.drop_contracts.get(&performer) {
            Some(first) => first.reject_second(written, "Drop"),
            None => {
                self.drop_contracts.insert(performer, written);
                Ok(())
            }
        }
    }

    /// Records the methods of `perform` by the type and the name, for the calls that are written
    /// with one of them.
    pub(super) fn register_performed_methods(&mut self, perform: &PerformDecl, role: &str) {
        let Some(performer) = self.performer(&perform.target) else { return };
        self.callees.declare_performed(perform, performer);
        for method in &perform.methods {
            let key = (performer, method.name.clone());
            let roles = self.performance_methods.entry(key).or_default();
            roles.insert(role.to_owned(), method.signature());
        }
    }
}
