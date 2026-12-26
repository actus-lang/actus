//! Array fields of a pack whose elements are bits of the storage (ADR-0042): a verb that takes one
//! gets its elements for the call, and nothing can keep a view of it.

use crate::ast::{Argument, Expr, ReturnAccess, Role};

use super::values::{borrowed_value, branch_arms};
use crate::parser::expression_span;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::VerbSignature;
use crate::semantic::errors::{PackLayoutError, SemanticError, SemanticErrorKind};

impl Analyzer {
    /// Rejects `value` where a view of it is kept, when it is an array field of a pack that lies
    /// nowhere as an array: a binding, a field, a payload, the result of a verb or the subject of a
    /// `case` would observe a place that no participant has. An `if` or a `case` is judged by the
    /// values of its arms.
    /// REQ-VIEW-0120
    pub(in crate::semantic) fn reject_kept_bits(&self, value: &Expr) -> Result<(), SemanticError> {
        self.bits_in(value).map_or(Ok(()), Err)
    }

    /// Rejects an array field of a pack that lies nowhere as an array as a participant of a call
    /// that hands on a view of it: the result is a view, or holds one.
    /// REQ-VIEW-0120
    pub(in crate::semantic) fn reject_bits_handed_on(
        &self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        let holds =
            || signature.return_type_name.as_ref().is_some_and(|ty| self.type_holds_view(ty));
        if signature.return_access != Some(ReturnAccess::Abs) && !holds() {
            return Ok(());
        }
        arguments
            .iter()
            .zip(parameter_indices)
            .filter(|(_, index)| matches!(signature.params[**index].1, Role::Abs | Role::Ins))
            .try_for_each(|(argument, _)| self.reject_kept_bits(&argument.expression))
    }

    /// The error for a view of `value` that is kept, when `value` is such a field, or an `if` or a
    /// `case` with an arm that yields one.
    pub(super) fn bits_in(&self, value: &Expr) -> Option<SemanticError> {
        let value = borrowed_value(value);
        match value {
            Expr::FieldAccess { object, field, .. } => {
                let place = self.place_type(object)?;
                let pack = self.named_pack(&place)?;
                let declared = pack.fields.iter().find(|declared| declared.name == *field)?;
                if declared.ty.name != "Array" || pack.array_place(field).is_some() {
                    return None;
                }
                let (pack, field) = (pack.name.clone(), field.clone());
                let kind = SemanticErrorKind::PackLayout(PackLayoutError::KeptBits { pack, field });
                Some(SemanticError { kind, span: expression_span(value) })
            }
            Expr::If { .. } | Expr::Case { .. } => {
                let mut arms = Vec::new();
                branch_arms(value, None, &mut arms);
                arms.into_iter().find_map(|(arm, _)| {
                    let key = self.expression_cache_key(expression_span(arm));
                    self.arm_values.get(&key)?.kept_bits.clone()
                })
            }
            _ => None,
        }
    }
}
