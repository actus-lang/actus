//! Exclusive loans that a call is about to take while its arguments are
//! still being analysed (ADR-0020, BUG-0144).

use super::analyzer::Analyzer;
use super::calls::VerbSignature;
use super::calls::shapes::argument_span;
use super::errors::{SemanticError, SemanticErrorKind};
use super::loans::{field_path, loan_place_path, paths_overlap};
use crate::ast::{Argument, Expr, Role};
use crate::lexer::SourceSpan;

impl Analyzer {
    /// REQ-VIEW-0046: records every root and field path that the call lends
    /// with `ins` as a pending loan before its arguments are analysed, and
    /// rejects an `ins` loan of a path that an enclosing call already lends.
    /// Returns the length of the pending list before this call, for
    /// `end_pending_call_loans`.
    pub(super) fn begin_pending_call_loans(
        &mut self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<usize, SemanticError> {
        let lent = arguments
            .iter()
            .zip(parameter_indices)
            .filter(|(_, parameter_index)| signature.params[**parameter_index].1 == Role::Ins);
        self.begin_pending_loans(lent.map(|(argument, _)| argument))
    }

    /// [`Analyzer::begin_pending_call_loans`] of the arguments `lent`, which the call lends with
    /// `ins`.
    /// REQ-VIEW-0046
    pub(super) fn begin_pending_loans<'c>(
        &mut self,
        arguments: impl Iterator<Item = &'c Argument>,
    ) -> Result<usize, SemanticError> {
        let enclosing = self.pending_call_loans.len();
        let mut lent = Vec::new();
        for argument in arguments {
            let Some(root) = self.root_binding_index(&argument.expression) else { continue };
            let path = loan_place_path(&argument.expression);
            self.reject_write_to_pending_loan(root, &path, argument_span(argument))?;
            lent.push((root, path));
        }
        self.pending_call_loans.extend(lent);
        Ok(enclosing)
    }

    /// Forgets the pending loans of a call once its arguments are analysed.
    pub(super) fn end_pending_call_loans(&mut self, enclosing: usize) {
        self.pending_call_loans.truncate(enclosing);
    }

    /// REQ-VIEW-0046: an assignment, a mutation, a drop or a new `ins` loan
    /// of `path` in the binding `index` is rejected while an enclosing call
    /// lends an overlapping path of that binding with `ins`; the whole binding
    /// overlaps every field of it (BUG-0213).
    pub(super) fn reject_write_to_pending_loan(
        &self,
        index: usize,
        path: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self
            .pending_call_loans
            .iter()
            .any(|(root, lent)| *root == index && paths_overlap(lent, path))
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::ExclusiveLoanAlias {
                    name: self.model.bindings[index].name.clone(),
                },
                span,
            });
        }
        Ok(())
    }

    /// REQ-VIEW-0046: the write target `object.field` (or the whole binding
    /// when `field` is empty), checked against the pending loans.
    pub(super) fn reject_write_to_pending_place(
        &self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(root) = self.root_binding_index(object) else { return Ok(()) };
        let path = match loan_place_path(object) {
            path if field.is_empty() || object.is_element_place() => path,
            path => field_path(&path, field),
        };
        self.reject_write_to_pending_loan(root, &path, span)
    }
}
