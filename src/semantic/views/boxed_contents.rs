//! REQ-STD-0020: a view of a box as a view of its contents. Where a program
//! takes a view of a type `T`, a place that names a box of `T` is observed
//! through its contents, as it is by an `abs` parameter. The view freezes the
//! box, which is the owner of the contents.

use crate::ast::{Expr, TypeName};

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
        branch_arms(unborrowed(value), None, &mut branches);
        let names_box = |(branch, _): &(&Expr, _)| self.names_box_of(expected, branch);
        if !branches.iter().all(names_box) {
            return false;
        }
        let start = self.model.verb_cleanups.last().map_or(0, |record| record.viewed.start);
        for (branch, _) in branches {
            let span = expression_span(unborrowed(branch));
            if !self.model.viewed_contents[start..].contains(&span) {
                self.model.viewed_contents.push(span);
            }
        }
        true
    }

    /// Whether `value` names a place that holds a box of `expected`. A value
    /// that no place holds is no one's to observe: its box would end with it.
    fn names_box_of(&self, expected: &TypeName, value: &Expr) -> bool {
        let place = unborrowed(value);
        let mut root = place;
        while let Expr::FieldAccess { object, .. } | Expr::Index { target: object, .. } = root {
            root = object;
        }
        let named =
            matches!(root, Expr::Identifier { .. }) || self.abs_view_result(place).is_some();
        let found = self.resolved_type_name(place).filter(|_| named);
        found.as_ref().and_then(TypeName::boxed_contents).is_some_and(|contents| {
            let expected = TypeName { reference_role: None, ..expected.clone() };
            *contents == expected
        })
    }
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
