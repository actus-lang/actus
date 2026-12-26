//! What the arms of an analysed `if` or `case` yield: the names in the value of an arm are the ones
//! that the arm sees, so each value is judged where its arm is analysed.

use crate::ast::{Expr, HeldType, Role};

use super::values::{borrowed_value, branch_arms};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::types::differing_names;

/// What is known of a value that an arm of an `if` or a `case` yields.
#[derive(Clone, Debug)]
pub(crate) struct ArmValue {
    /// How a diagnostic names the value when it is a view.
    pub(super) view: Option<String>,
    /// Whether the value makes a fresh owner.
    makes_owner: bool,
    /// The depth of the scope that declares the owner that the value names, or names a part of.
    owner_depth: Option<usize>,
    /// The type of the value.
    pub(super) ty: Option<HeldType>,
    /// The type of the value and of every participant on the path that it reads, from the value to
    /// the participant that the path starts from.
    path_types: Vec<Option<HeldType>>,
    /// The name of the `ins` loan that the value is, if it is one.
    pub(in crate::semantic) loan: Option<String>,
    /// The error where a view of the value is kept, when no view of it can be.
    pub(super) kept_bits: Option<SemanticError>,
}

impl Analyzer {
    /// Records what is known of `value`, which the arm that is analysed yields. The names that it
    /// uses are the ones that the arm sees.
    /// REQ-VIEW-0094, REQ-VIEW-0098
    pub(super) fn judge_arm(&mut self, value: &Expr) {
        let judged = ArmValue {
            view: self.branch_view_name(value),
            makes_owner: self.yields_fresh_owner(value),
            owner_depth: self.named_owner_depth(value),
            ty: self.type_of(borrowed_value(value)),
            path_types: self.path_types(value),
            loan: self.branch_loan_name(value),
            kept_bits: self.bits_in(value),
        };
        let key = self.expression_cache_key(crate::parser::expression_span(value));
        self.arm_values.insert(key, judged);
    }

    /// What is known of `value`, which an arm of an analysed `if` or `case` yields.
    pub(in crate::semantic) fn arm_value(&self, value: &Expr) -> &ArmValue {
        let span = crate::parser::expression_span(value);
        self.arm_values.get(&self.expression_cache_key(span)).unwrap_or_else(|| {
            panic!(
                "internal compiler error: the arm that yields the value at {span:?} is not analysed"
            )
        })
    }

    /// The types that [`ArmValue::path_types`] holds.
    fn path_types(&self, value: &Expr) -> Vec<Option<HeldType>> {
        let mut place = borrowed_value(value);
        let mut types = vec![self.type_of(place)];
        while let Expr::FieldAccess { object: from, .. } | Expr::Index { target: from, .. } = place
        {
            types.push(self.type_of(from));
            place = from.ungrouped();
        }
        types
    }

    /// Whether the arms of `conditional` choose among participants of one type, when each arm
    /// reads the last `reads` steps of a path that the program writes once, after the choice: one
    /// participant is observed there, and its type does not depend on the arm that is taken.
    /// GitHub issue #294.
    /// REQ-TYPE-0059
    pub(in crate::semantic) fn validate_chosen_types(
        &self,
        conditional: &Expr,
        reads: usize,
    ) -> Result<(), SemanticError> {
        if reads == 0 {
            return Ok(());
        }
        let mut arms = Vec::new();
        branch_arms(conditional, None, &mut arms);
        let mut chosen = arms.into_iter().filter_map(|(value, _)| {
            let key = self.expression_cache_key(crate::parser::expression_span(value));
            let chosen = self.arm_values.get(&key)?.path_types.get(reads)?;
            Some(((*chosen)?, value))
        });
        let Some((expected, _)) = chosen.next() else { return Ok(()) };
        let Some((found, value)) = chosen.find(|(found, _)| !found.same_type(expected)) else {
            return Ok(());
        };
        let span = crate::parser::expression_span(value);
        let (expected, found) =
            differing_names(&self.spelled(expected, span), &self.spelled(found, span));
        let construct = if matches!(conditional, Expr::If { .. }) { "if" } else { "case" };
        Err(SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: construct.to_owned(),
                parameter: "branches".to_owned(),
                expected,
                found,
            },
            span,
        })
    }

    /// Whether the value `value` of an arm of a conditional makes a fresh owner for the place that
    /// receives the conditional in the scope that is analysed: it is one, or it names an owner
    /// that an arm around it declares or that the pattern of one binds, or a part of such an
    /// owner, which leaves the conditional only as its value. An `abs` binding and an `abs` field
    /// judge their value by this one definition.
    /// REQ-VIEW-0098, REQ-CLEAN-0082, REQ-CLEAN-0097, BUG-0216
    pub(super) fn arm_makes_fresh_owner(&self, value: &Expr) -> bool {
        let judged = self.arm_value(value);
        judged.makes_owner || judged.owner_depth.is_some_and(|depth| depth > self.scopes.len())
    }

    /// The depth of the scope that declares the owner that `value`, no view, is a place of.
    fn named_owner_depth(&self, value: &Expr) -> Option<usize> {
        let root = value.place_root().filter(|_| !self.is_observed(value))?;
        let index = self.named_binding(root, crate::parser::expression_span(value))?;
        matches!(self.model.bindings[index].role, Role::Erg | Role::Dat)
            .then(|| self.binding_scope_depth[&index])
    }
}
