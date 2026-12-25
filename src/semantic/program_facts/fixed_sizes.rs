//! REQ-TYPE-0048: the elements of a `Region[T]` have one size, which is fixed
//! where the program is compiled. `size_of[T]()` and `align_of[T]()` ask for the
//! same of their type.

use std::collections::BTreeSet;

use crate::ast::{DeclarationIdentity, PrimitiveType, TypeName, primitive_type};
use crate::semantic::analyzer::canonical_type_name;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

use super::program::{ProgramFacts, substitution_of};
use super::unit_facts::{Storage, declaration_key, identity_key};

impl ProgramFacts<'_> {
    /// Rejects, with `E1088`, a type of the program whose elements have no fixed size: where the
    /// type is written, or, for one that a generic verb makes of its type parameters, at the call
    /// that gives them.
    /// REQ-TYPE-0048
    pub(super) fn reject_unsized_elements(&self) -> Result<(), SemanticError> {
        self.check_types(&mut |type_name, span, maker| match self.unsized_element(type_name) {
            Some(element) => {
                let span = if maker.is_some() { span } else { element.span };
                let element = canonical_type_name(element);
                let kind = SemanticErrorKind::InvalidRegionElementType { element };
                Err(SemanticError { kind, span })
            }
            None => Ok(()),
        })
    }

    /// The element of a region in `type_name` that has no fixed size.
    fn unsized_element<'a>(&self, type_name: &'a TypeName) -> Option<&'a TypeName> {
        let elements = type_name.arguments.iter();
        let region = type_name.is_language_type("Region");
        elements.clone().find(|element| region && !self.has_fixed_size(element)).or_else(|| {
            type_name.arguments.iter().find_map(|argument| self.unsized_element(argument))
        })
    }

    /// Whether the size of `type_name` is fixed: that of a scalar, a pack, or an array or a
    /// struct of such types. What a type parameter is, only a call tells.
    fn has_fixed_size(&self, type_name: &TypeName) -> bool {
        let mut entered = BTreeSet::new();
        let mut parts = vec![type_name.clone()];
        while let Some(part) = parts.pop() {
            if !entered.insert(identity_key(&part)) {
                continue;
            }
            match self.parts_of_size(&part) {
                Some(found) => parts.extend(found),
                None => return false,
            }
        }
        true
    }

    /// The types that the size of `type_name` is made of; `None` when it is not fixed.
    fn parts_of_size(&self, type_name: &TypeName) -> Option<Vec<TypeName>> {
        if type_name.resolved_identity().is_some_and(DeclarationIdentity::is_type_parameter) {
            return Some(Vec::new());
        }
        if let Some(shape) = self.types.get(declaration_key(type_name).as_str()) {
            let Storage::Fields { parts, .. } = &shape.storage else { return None };
            let given = substitution_of(type_name, &shape.parameters);
            return Some(parts.iter().map(|part| given.apply(part)).collect());
        }
        if type_name.is_language_type("Array") {
            return type_name.arguments.first().map(|element| vec![element.clone()]);
        }
        is_scalar(type_name).then(Vec::new)
    }
}

/// Whether `type_name` is a type of the language whose size is not fixed, whatever it is made of.
/// REQ-TYPE-0048
pub(in crate::semantic) fn is_unsized_language_type(type_name: &TypeName) -> bool {
    matches!(type_name.resolved_identity(), Some(DeclarationIdentity::Builtin { .. }))
        && !type_name.is_language_type("Array")
        && !is_scalar(type_name)
}

fn is_scalar(type_name: &TypeName) -> bool {
    let name = type_name.name.as_str();
    let scalar = matches!(name, "Int" | "Bool")
        || primitive_type(name).is_some_and(|ty| !matches!(ty, PrimitiveType::Void));
    scalar && type_name.arguments.is_empty()
}
