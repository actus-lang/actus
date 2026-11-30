use crate::ast::Expr;

use super::super::analyzer::Analyzer;

impl Analyzer {
    pub(super) fn generic_role_for_expression(&self, expression: &Expr) -> Option<String> {
        let type_name =
            super::super::analyzer::canonical_type_name(&self.resolved_type_name(expression)?);
        self.generic_bounds
            .get(&type_name)
            .and_then(|bounds| bounds.iter().find(|bound| self.role_types.contains_key(*bound)))
            .cloned()
    }
}
