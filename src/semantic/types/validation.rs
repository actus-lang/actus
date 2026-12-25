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
        self.validate_expected_literal(initializer, expected_type)?;
        self.validate_named_value_type(name, expected_type, initializer, span)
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
        let (expected, found) = self.mismatched_type_names(expected, value);
        Err(SemanticError {
            kind: SemanticErrorKind::BindingTypeMismatch {
                binding: binding.to_owned(),
                expected,
                found,
            },
            span,
        })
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
