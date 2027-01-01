//! Parts of a value that lie nowhere as a value of their type does (ADR-0042): an array field of a
//! pack whose elements are bits of the storage, and a part of a packed struct. A verb that takes
//! one gets the value for the call, and nothing can keep a view of it.

use crate::ast::{
    Argument, Expr, PrimitiveType, ReturnAccess, Role, StructFieldRole, TypeName, primitive_type,
};

use super::values::{borrowed_value, branch_arms};
use crate::parser::expression_span;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::VerbSignature;
use crate::semantic::errors::{PackLayoutError, SemanticError, SemanticErrorKind};
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    /// Rejects `value` where a view of it is kept, when it is an array field of a pack that lies
    /// nowhere as an array, or a part of a packed struct that is not aligned: a binding, a field, a payload, the result of a verb or the subject of a
    /// `case` would observe a place that no participant has. An `if` or a `case` is judged by the
    /// values of its arms.
    /// REQ-VIEW-0120
    pub(in crate::semantic) fn reject_kept_bits(&self, value: &Expr) -> Result<(), SemanticError> {
        self.bits_in(value).map_or(Ok(()), Err)
    }

    /// Rejects a part that lies nowhere as a value of its type as a participant of a call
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

    /// The error for a view of `value` that is kept, when `value` is such a part, or an `if` or a
    /// `case` with an arm that yields one.
    pub(super) fn bits_in(&self, value: &Expr) -> Option<SemanticError> {
        let value = borrowed_value(value);
        match value {
            Expr::FieldAccess { object, field, .. } => {
                let bits = self.field_of_bits(object, field);
                let kind = bits.or_else(|| self.unaligned_part(value))?;
                let kind = SemanticErrorKind::PackLayout(kind);
                Some(SemanticError { kind, span: expression_span(value) })
            }
            Expr::Index { .. } => {
                let kind = SemanticErrorKind::PackLayout(self.unaligned_part(value)?);
                Some(SemanticError { kind, span: expression_span(value) })
            }
            Expr::If { .. } | Expr::Case { .. } => {
                let mut arms = Vec::new();
                branch_arms(value, None, &mut arms);
                arms.into_iter()
                    .find_map(|(arm, _)| self.nodes.arm_values.get(&arm.id())?.kept_bits.clone())
            }
            _ => None,
        }
    }

    /// The array field `field` of the pack `object`, when it lies nowhere as an array.
    fn field_of_bits(&self, object: &Expr, field: &str) -> Option<PackLayoutError> {
        let pack = self.place_type(object)?;
        let pack = self.named_pack(&pack)?;
        let declared = pack.fields.iter().find(|declared| declared.name == field)?;
        let is_bits = declared.ty.name == "Array" && pack.array_place(field).is_none();
        is_bits
            .then(|| PackLayoutError::KeptBits { pack: pack.name.clone(), field: field.to_owned() })
    }

    /// The part `value` of a packed struct, at any depth, when a value of its type needs an
    /// address that is aligned. A part that is one word is a value, and no view keeps its place.
    /// REQ-VIEW-0120
    fn unaligned_part(&self, value: &Expr) -> Option<PackLayoutError> {
        let mut inner = value;
        let owner = loop {
            inner = match inner {
                Expr::FieldAccess { object, .. } => object,
                Expr::Index { target, .. } => target,
                Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => expression,
                _ => return None,
            };
            let place = self.place_type(inner)?;
            let definition = self.named_struct(&place);
            if definition.and_then(|definition| definition.repr()).is_some_and(|r| r.is_packed()) {
                break canonical_type_name(&place);
            }
        };
        let part = self.place_type(value)?;
        let is_word = |held| self.is_value_type(held) || self.is_payload_free_enum(held);
        let is_kept_place = !self.type_of(value).is_some_and(is_word) && !self.lies_anywhere(&part);
        is_kept_place
            .then(|| PackLayoutError::KeptUnalignedPart { owner, part: canonical_type_name(&part) })
    }

    /// Whether a value of `type_name` can lie at any address, because none of its parts takes more
    /// than one byte or is read as more than one.
    fn lies_anywhere(&self, type_name: &TypeName) -> bool {
        if let Some(definition) = self.named_struct(type_name) {
            let repr = definition.repr().unwrap_or(crate::ast::Repr::C);
            let is_value = |role: &StructFieldRole| matches!(role, StructFieldRole::Value);
            return repr.is_packed()
                || repr.alignment().is_none_or(|alignment| alignment == 1)
                    && definition.fields.iter().all(|field| {
                        let held = self.specialized_field_type(type_name, &field.name);
                        is_value(&field.role) && held.is_some_and(|held| self.lies_anywhere(&held))
                    });
        }
        match (type_name.name.as_str(), type_name.arguments.as_slice()) {
            ("Array", [element, _]) => self.lies_anywhere(element),
            ("Bool", []) => true,
            (name, _) => {
                matches!(primitive_type(name), Some(PrimitiveType::Integer { width, .. }) if width <= 8)
            }
        }
    }
}
