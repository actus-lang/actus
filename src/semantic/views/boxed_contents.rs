//! REQ-STD-0020: a view of a box as a view of its contents. Where a program
//! takes a view of a type `T`, a place that names a box of `T` is observed
//! through its contents, as it is by an `abs` parameter. The view freezes the
//! box, which is the owner of the contents.

use crate::ast::{Block, Expr, TypeName};

use super::values::branch_arms;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::shapes::expression_span;

impl Analyzer {
    /// REQ-STD-0020: whether `value`, where a view of `expected` is taken, is
    /// a view of the contents of a box: it names a box of `expected`, or every
    /// branch of it names one. If it is, each place that names one is recorded,
    /// so that code generation takes the address of the contents.
    pub(in crate::semantic) fn views_boxed_contents(
        &mut self,
        expected: &TypeName,
        value: &Expr,
    ) -> bool {
        let mut branches = Vec::new();
        let value = unborrowed(value);
        branch_arms(value, None, &mut branches);
        let names_box = |(branch, _): &(&Expr, _)| {
            let found = match value {
                Expr::If { .. } | Expr::Case { .. } => self.arm_value(branch).ty.clone(),
                _ => self.resolved_type_name(unborrowed(branch)),
            };
            self.names_box_of(expected, branch, found)
        };
        if !branches.iter().all(names_box) {
            return false;
        }
        let start = self.model.verb_cleanups.last().map_or(0, |record| record.viewed.start);
        for (branch, _) in branches {
            // What the arm makes has no place: the holder of the view decides who holds it.
            if matches!(value, Expr::If { .. } | Expr::Case { .. })
                && self.arm_makes_fresh_owner(branch)
            {
                continue;
            }
            let span = expression_span(unborrowed(branch));
            if !self.model.viewed_contents[start..].contains(&span) {
                self.model.viewed_contents.push(span);
            }
        }
        true
    }

    /// Whether `value` names a place that holds a box of `expected`. A value
    /// that no place holds is no one's to observe: its box would end with it.
    fn names_box_of(&self, expected: &TypeName, value: &Expr, found: Option<TypeName>) -> bool {
        let place = unborrowed(value);
        let mut root = place;
        while let Expr::FieldAccess { object, .. } | Expr::Index { target: object, .. } = root {
            root = object;
        }
        let named =
            matches!(root, Expr::Identifier { .. }) || self.abs_view_result(place).is_some();
        named && found.as_ref().is_some_and(|found| holds_contents(found, expected))
    }

    /// The type of the box that an arm of the conditional value with `arms` makes, where a view
    /// of the contents, which are an `observed`, is taken. No other participant holds that box.
    /// REQ-CLEAN-0082, REQ-VIEW-0098
    pub(in crate::semantic) fn made_box(
        &self,
        observed: &TypeName,
        arms: &[(&Expr, Option<&Block>)],
    ) -> Option<TypeName> {
        let made = arms.iter().filter(|(arm, _)| self.arm_makes_fresh_owner(arm));
        let mut types = made.filter_map(|(arm, _)| self.arm_value(arm).ty.as_ref());
        types.find(|made| holds_contents(made, observed)).cloned()
    }
}

/// Whether `found` is a box of the contents `expected`.
fn holds_contents(found: &TypeName, expected: &TypeName) -> bool {
    let expected = TypeName { reference_role: None, ..expected.clone() };
    found.boxed_contents() == Some(&expected)
}

/// `value` without `ref` and the parentheses around it.
fn unborrowed(value: &Expr) -> &Expr {
    match value {
        Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => {
            unborrowed(expression)
        }
        _ => value,
    }
}
