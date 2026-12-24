//! What the arms of an analysed `if` or `case` yield: the names in the value of an arm are the ones
//! that the arm sees, so each value is judged where its arm is analysed.

use crate::ast::{Expr, Role, TypeName};

use super::values::borrowed_value;
use crate::semantic::analyzer::Analyzer;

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
    pub(super) ty: Option<TypeName>,
    /// The name of the `ins` loan that the value is, if it is one.
    pub(in crate::semantic) loan: Option<String>,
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
            ty: self.resolved_type_name(borrowed_value(value)),
            loan: self.branch_loan_name(value),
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
        let root = value.place_root().filter(|_| !self.is_view_value(value))?;
        let index = self.named_binding(root, crate::parser::expression_span(value))?;
        matches!(self.model.bindings[index].role, Role::Erg | Role::Dat)
            .then(|| self.binding_scope_depth[&index])
    }
}
