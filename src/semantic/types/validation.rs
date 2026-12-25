use crate::ast::{BuiltinType, Expr, PrimitiveType, TypeName, lookup_builtin_type, primitive_type};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{DeclaredPlace, SemanticError, SemanticErrorKind, VoidPlaceFault};
use crate::semantic::calls::shapes::literal_takes_type;

impl Analyzer {
    /// REQ-OWN-0122, REQ-DIAG-0034: a participant never has the type `Void`, so a program declares
    /// no place of that type (E1141). REQ-CG-0057: an accepted program that is analysed for its
    /// lowering holds the instances of its generic verbs, which are not written and keep the
    /// places that their verbs declare.
    pub(in crate::semantic) fn reject_void_declaration(
        &self,
        type_name: &TypeName,
        place: impl FnOnce() -> DeclaredPlace,
    ) -> Result<(), SemanticError> {
        if self.accepted || !type_name.holds_nothing() {
            return Ok(());
        }
        let kind = SemanticErrorKind::VoidPlace(VoidPlaceFault::Declared(place()));
        Err(SemanticError { kind, span: type_name.span })
    }

    /// The type of the value that `expression` hands over; `None` when it hands over nothing,
    /// because it has no type or the type `Void`.
    /// REQ-CG-0057: in an instance that gives `Void` to a type parameter, a node at which the
    /// verb hands over a value of that parameter hands over a participant without bytes.
    pub(in crate::semantic) fn handed_type_name(&self, expression: &Expr) -> Option<String> {
        self.expression_type_name(expression)
            .filter(|name| name != "Void" || self.void_participants.contains(&expression.id()))
    }

    pub(crate) fn validate_void_expression(
        &self,
        expression: &Expr,
        expected: &TypeName,
    ) -> Result<(), SemanticError> {
        if primitive_type(&expected.name) != Some(PrimitiveType::Void)
            || self.void_participants.contains(&expression.id())
        {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ReturnTypeMismatch {
                expected: "Void".to_owned(),
                found: self.expression_type_name(expression).unwrap_or_else(|| "value".to_owned()),
            },
            span: expected.span,
        })
    }

    pub(crate) fn resolve_binding_type(
        &mut self,
        declared_type: Option<&TypeName>,
        initializer: &Expr,
        _span: SourceSpan,
    ) -> Result<Option<BuiltinType>, SemanticError> {
        if let Some(type_name) = declared_type {
            self.validate_derived_type(type_name)?;
            return Ok(lookup_builtin_type(&type_name.name));
        }
        Ok(self.expression_type(initializer))
    }

    pub(crate) fn validate_declared_initializer(
        &self,
        name: &str,
        declared_type: Option<&TypeName>,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(expected_type) = declared_type else { return Ok(()) };
        let normalized_type = expected_type.clone();
        let expected_type = &normalized_type;
        let expected_name = crate::semantic::analyzer::canonical_type_name(expected_type);
        if self.struct_types.contains_key(&expected_type.name)
            || self.pack_types.contains_key(&expected_type.name)
        {
            return self.validate_aggregate_initializer(name, &expected_name, initializer, span);
        }
        if self.enum_types.contains_key(&expected_type.name) {
            return self.validate_enum_initializer(name, &expected_name, initializer, span);
        }
        self.validate_scalar_initializer(name, expected_type, &expected_name, initializer, span)
    }

    fn validate_aggregate_initializer(
        &self,
        name: &str,
        expected: &str,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let found = self
            .expression_struct_type(initializer)
            .or_else(|| self.expression_pack_type(initializer))
            .or_else(|| self.expression_type_name(initializer))
            .unwrap_or_else(|| "unknown".to_owned());
        self.ensure_named_binding_type(name, expected, found, span)
    }

    fn validate_enum_initializer(
        &self,
        name: &str,
        expected: &str,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let found = self.expression_type_name(initializer).unwrap_or_else(|| "unknown".to_owned());
        self.ensure_named_binding_type(name, expected, found, span)
    }

    fn validate_scalar_initializer(
        &self,
        name: &str,
        expected_type: &TypeName,
        expected: &str,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_expected_literal(initializer, expected_type)?;
        if primitive_type(&expected_type.name).is_some() {
            return self.validate_named_value_type(name, expected_type, initializer, span);
        }
        let found = self.expression_type_name(initializer).unwrap_or_else(|| "unknown".to_owned());
        self.ensure_named_binding_type(name, expected, found, span)
    }

    fn ensure_named_binding_type(
        &self,
        name: &str,
        expected: &str,
        found: String,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if type_names_match(expected, &found) {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::BindingTypeMismatch {
                binding: name.to_owned(),
                expected: expected.to_owned(),
                found,
            },
            span,
        })
    }

    pub(crate) fn validate_binding_assignment(
        &self,
        index: usize,
        name: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if let Some(expected) = self.named_binding_type(index) {
            return self.validate_named_value_type(name, &expected, value, span);
        }
        let Some(expected) = self.model.bindings[index].ty else { return Ok(()) };
        let Some(found) = self.expression_type(value) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::BindingTypeMismatch {
                    binding: name.to_owned(),
                    expected: expected.spec().name.to_owned(),
                    found: self.expression_type_name(value).unwrap_or_else(|| "unknown".to_owned()),
                },
                span,
            });
        };
        self.ensure_binding_type(name, expected, found, span)
    }

    fn named_binding_type(&self, index: usize) -> Option<TypeName> {
        if let Some(type_name) = self.binding_type_names.get(&index) {
            return Some(type_name.clone());
        }
        if let Some(type_name) = self.binding_struct_type_applications.get(&index) {
            return Some(type_name.clone());
        }
        if let Some(type_name) = self.binding_struct_type_names.get(&index) {
            return Some(type_name.clone());
        }
        if let Some(type_name) = self.binding_enum_type_applications.get(&index) {
            return Some(type_name.clone());
        }
        let type_name = self
            .binding_struct_types
            .get(&index)
            .or_else(|| self.binding_enum_types.get(&index))?;
        Some(type_name.clone())
    }

    pub(crate) fn validate_named_value_type(
        &self,
        binding: &str,
        expected: &TypeName,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if literal_takes_type(&expected.name, value) || self.value_has_type(expected, value) {
            return Ok(());
        }
        let expected_name = super::super::analyzer::canonical_type_name(expected);
        let found = self.expression_type_name(value).unwrap_or_else(|| "unknown".to_owned());
        Err(SemanticError {
            kind: SemanticErrorKind::BindingTypeMismatch {
                binding: binding.to_owned(),
                expected: expected_name,
                found,
            },
            span,
        })
    }

    /// Whether `value` has the type `expected`: both have one name, or name one declaration.
    pub(in crate::semantic) fn value_has_type(&self, expected: &TypeName, value: &Expr) -> bool {
        let expected_name = super::super::analyzer::canonical_type_name(expected);
        self.expression_type_name(value)
            .is_some_and(|found| type_names_match(&expected_name, &found))
            || self
                .resolved_type_name(value)
                .is_some_and(|found| same_declarations(expected, &found))
    }

    /// Rejects `value`, a part that only observes, as what the owner `binding` holds from now on.
    /// `declared` is the type of the binding; the instance of a generic verb may give one that is a
    /// view.
    /// REQ-OWN-0127
    pub(in crate::semantic) fn reject_observed_part(
        &self,
        binding: &str,
        declared: Option<&TypeName>,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if declared.is_some_and(|declared| declared.reference_role.is_some()) {
            return Ok(());
        }
        let Some((expected, found)) = self.observed_part_types(value) else { return Ok(()) };
        let binding = binding.to_owned();
        let kind = SemanticErrorKind::BindingTypeMismatch { binding, expected, found };
        Err(SemanticError { kind, span })
    }

    fn ensure_binding_type(
        &self,
        name: &str,
        expected: BuiltinType,
        found: BuiltinType,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if expected == found {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::BindingTypeMismatch {
                binding: name.to_owned(),
                expected: expected.spec().name.to_owned(),
                found: found.spec().name.to_owned(),
            },
            span,
        })
    }
}

/// Both types name the same declarations (ADR-0108), whatever spelling
/// (`Metrics` or `shapes::Metrics`) each side was written with.
fn same_declarations(expected: &TypeName, found: &TypeName) -> bool {
    expected.resolved.is_some()
        && expected.resolved == found.resolved
        && expected.arguments.len() == found.arguments.len()
        && expected
            .arguments
            .iter()
            .zip(&found.arguments)
            .all(|(expected, found)| same_declarations(expected, found))
}

fn type_names_match(expected: &str, found: &str) -> bool {
    strip_reference_role(expected) == strip_reference_role(found)
}

fn strip_reference_role(type_name: &str) -> &str {
    type_name
        .strip_prefix("abs ")
        .or_else(|| type_name.strip_prefix("ins "))
        .or_else(|| type_name.strip_prefix("erg "))
        .or_else(|| type_name.strip_prefix("dat "))
        .unwrap_or(type_name)
}
