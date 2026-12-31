//! What a name is inside a generic declaration: one of its type parameters, and which kind.

use crate::ast::{HeldType, TypeName};

use super::analyzer::Analyzer;
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    pub(in crate::semantic) fn is_generic_parameter(&self, name: &str) -> bool {
        self.generic_scopes.iter().rev().any(|scope| scope.contains(name))
    }

    /// REQ-COPY-0032: whether `name` is a type parameter with the bound `Numeric`. Only a number can be
    /// given for it, so what has this type is a value and not a participant, like a scalar.
    pub(in crate::semantic) fn is_numeric_parameter(&self, name: &str) -> bool {
        self.is_generic_parameter(name)
            && self
                .generic_bounds
                .get(name)
                .is_some_and(|bounds| bounds.iter().any(|bound| bound == "Numeric"))
    }

    /// Whether `held` is a type parameter that only a number can be given for. A declared type of
    /// the same name is none.
    /// REQ-TYPE-0075, REQ-TYPE-0081
    pub(in crate::semantic) fn is_numeric_parameter_type(&self, held: HeldType) -> bool {
        let identity = held.ty.declaration().identity();
        identity.is_type_parameter()
            && identity.declared_name().is_some_and(|name| self.is_numeric_parameter(name))
    }

    /// Whether what has the type parameter `name` is a participant: a type parameter is judged
    /// for the worst case, a resource (ADR-0126), unless only a number can be given for it.
    /// REQ-OWN-0037, REQ-COPY-0032
    pub(in crate::semantic) fn is_participant_parameter(&self, name: &str) -> bool {
        self.is_generic_parameter(name) && !self.is_numeric_parameter(name)
    }

    pub(in crate::semantic) fn is_const_generic_parameter(&self, name: &str) -> bool {
        self.const_generic_scopes.iter().rev().any(|scope| scope.contains(name))
    }

    /// How a message names the type `type_name` of a participant, which may be a dynamic object.
    pub(super) fn participant_name(&self, type_name: &TypeName) -> String {
        let name = canonical_type_name(type_name);
        match self.role_types.contains_key(&type_name.name) {
            true => format!("dynamic {name}"),
            false => name,
        }
    }

    pub(super) fn contains_generic_parameter(&self, type_name: &TypeName) -> bool {
        self.is_generic_parameter(&type_name.name)
            || type_name.arguments.iter().any(|argument| self.contains_generic_parameter(argument))
    }
}
