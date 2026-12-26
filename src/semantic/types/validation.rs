use crate::ast::{BuiltinType, Expr, HeldType, TypeName, lookup_builtin_type};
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

    /// A place of the type `Void`, the result of a verb that hands nothing back, receives no value.
    /// REQ-CG-0079
    pub(crate) fn validate_void_expression(
        &self,
        expression: &Expr,
        expected: &TypeName,
    ) -> Result<(), SemanticError> {
        if !expected.holds_nothing() || self.void_participants.contains(&expression.id()) {
            return Ok(());
        }
        let found = match self.type_of(expression) {
            Some(held) => self.held_name(Some(held), expected.span),
            None => "value".to_owned(),
        };
        Err(SemanticError {
            kind: SemanticErrorKind::ReturnTypeMismatch { expected: "Void".to_owned(), found },
            span: expected.span,
        })
    }

    /// The builtin type of the binding that is declared as `declared_type`, or that takes its type
    /// from `initializer`, which the analysis has judged.
    /// REQ-CG-0079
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
        Ok(self
            .type_of(initializer)
            .and_then(HeldType::language_name)
            .and_then(lookup_builtin_type))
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
}
