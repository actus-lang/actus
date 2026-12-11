//! What a name is inside a generic declaration: one of its type parameters, and which kind.

use crate::ast::TypeName;

use super::analyzer::Analyzer;

impl Analyzer {
    pub(in crate::semantic) fn is_generic_parameter(&self, name: &str) -> bool {
        self.generic_scopes.iter().rev().any(|scope| scope.contains(name))
    }

    pub(in crate::semantic) fn is_const_generic_parameter(&self, name: &str) -> bool {
        self.const_generic_scopes.iter().rev().any(|scope| scope.contains(name))
    }

    pub(super) fn contains_generic_parameter(&self, type_name: &TypeName) -> bool {
        self.is_generic_parameter(&type_name.name)
            || type_name.arguments.iter().any(|argument| self.contains_generic_parameter(argument))
    }
}
