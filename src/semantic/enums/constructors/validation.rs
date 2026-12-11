use crate::semantic::OwnershipCause;
use std::collections::BTreeSet;

use crate::ast::{Argument, EnumPayload, Expr, PrimitiveType, Role, TypeName, primitive_type};
use crate::lexer::SourceSpan;

use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::shapes::integer_literal_takes_type;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

use super::{type_parsing, variants};

impl Analyzer {
    /// REQ-TYPE-0015: checks a constructor against the variant it names: the
    /// variant exists, the payload has the declared shape and each argument
    /// has the declared type.
    pub(in crate::semantic) fn validate_enum_constructor(
        &mut self,
        enum_type: &TypeName,
        variant: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let enum_name = enum_type.name.clone();
        let definition = self.enum_types[&enum_name].clone();
        let generic = !definition.generic_parameters.is_empty();
        if generic && !enum_type.arguments.is_empty() {
            self.validate_type_reference(enum_type)?;
        }
        let substitution = generic
            .then(|| {
                TypeSubstitution::for_type(
                    &definition.name,
                    &definition.generic_parameters,
                    &enum_type.arguments,
                    enum_type.span,
                )
            })
            .transpose()?;
        let Some(candidate) = variants::find_variant(&definition, variant).cloned() else {
            return Err(variants::unknown_variant(&enum_name, variant, span));
        };
        self.take_parts(|analyzer| match &candidate.payload {
            EnumPayload::Unit => {
                analyzer.validate_variant_count(&enum_name, variant, 0, arguments, span)
            }
            EnumPayload::Tuple(types) => analyzer.validate_tuple_constructor(
                &enum_name,
                variant,
                types,
                substitution.as_ref(),
                arguments,
                span,
            ),
            EnumPayload::Struct(fields) => analyzer.validate_named_constructor(
                &enum_name,
                variant,
                fields,
                substitution.as_ref(),
                arguments,
                span,
            ),
        })
    }

    fn validate_tuple_constructor(
        &mut self,
        enum_name: &str,
        variant: &str,
        types: &[TypeName],
        substitution: Option<&TypeSubstitution>,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_variant_count(enum_name, variant, types.len(), arguments, span)?;
        for (index, argument) in arguments.iter().enumerate() {
            if let Some(name) = &argument.name {
                return Err(SemanticError {
                    kind: SemanticErrorKind::EnumVariantArgumentName {
                        enum_name: enum_name.to_owned(),
                        variant: variant.to_owned(),
                        name: name.clone(),
                    },
                    span: variants::argument_span(argument),
                });
            }
            let expected = substitution
                .map(|substitution| substitution.apply(&types[index]))
                .unwrap_or_else(|| types[index].clone());
            self.validate_variant_argument(
                enum_name,
                variant,
                &index.to_string(),
                &expected,
                argument,
            )?;
        }
        Ok(())
    }

    fn validate_named_constructor(
        &mut self,
        enum_name: &str,
        variant: &str,
        fields: &[crate::ast::EnumField],
        substitution: Option<&TypeSubstitution>,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_variant_count(enum_name, variant, fields.len(), arguments, span)?;
        let mut seen = BTreeSet::new();
        for argument in arguments {
            let Some(name) = &argument.name else {
                return Err(SemanticError {
                    kind: SemanticErrorKind::EnumVariantArgumentUnnamed {
                        enum_name: enum_name.to_owned(),
                        variant: variant.to_owned(),
                    },
                    span: variants::argument_span(argument),
                });
            };
            if !seen.insert(name.clone()) {
                return Err(variants::named_argument_error(enum_name, variant, name, argument));
            }
            let Some(field) = fields.iter().find(|field| field.name == *name) else {
                return Err(variants::named_argument_error(enum_name, variant, name, argument));
            };
            let expected = substitution
                .map(|substitution| substitution.apply(&field.ty))
                .unwrap_or_else(|| field.ty.clone());
            self.validate_variant_argument(enum_name, variant, name, &expected, argument)?;
        }
        Ok(())
    }

    fn validate_variant_count(
        &self,
        enum_name: &str,
        variant: &str,
        expected: usize,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if expected == arguments.len() {
            return Ok(());
        }
        Err(variants::argument_count(enum_name, variant, expected, arguments.len(), span))
    }

    fn validate_variant_argument(
        &mut self,
        enum_name: &str,
        variant: &str,
        parameter: &str,
        expected: &TypeName,
        argument: &Argument,
    ) -> Result<(), SemanticError> {
        // `Result[Void, E].Ok(done())` builds the unit payload from a call that
        // returns nothing, so that call is not a missing value.
        let unit_payload = primitive_type(&expected.name) == Some(PrimitiveType::Void);
        self.drops_next_value = unit_payload;
        if unit_payload {
            self.visit_expression(&argument.expression)?;
        } else {
            self.visit_expression_with_expected(&argument.expression, Some(expected))?;
        }
        let found =
            self.expression_type_name(&argument.expression).unwrap_or_else(|| "unknown".to_owned());
        let expected_name = type_parsing::canonical_type_name(expected);
        // A view in a payload may observe the contents of a box.
        let views_box = expected.reference_role == Some(crate::ast::Role::Abs)
            && self.views_boxed_contents(expected, &argument.expression);
        if views_box
            || found == expected_name
            || found == variants::strip_reference_role(&expected_name)
            || integer_literal_takes_type(&expected_name, &argument.expression)
        {
            self.validate_expected_literal(&argument.expression, expected)?;
            self.store_enum_payload(
                &format!("{enum_name}.{variant}"),
                expected,
                &argument.expression,
                variants::argument_span(argument),
            )?;
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::EnumVariantArgumentTypeMismatch {
                variant: variant.to_owned(),
                parameter: parameter.to_owned(),
                expected: expected_name,
                found,
            },
            span: variants::argument_span(argument),
        })
    }

    /// Stores a constructor argument in an enum payload. A struct, an enum, a
    /// buffer, an arena, or any type that holds a resource moves into the
    /// enum value (ADR-0046 3, ADR-0059, ADR-0124).
    /// An `abs` payload is a read-only view instead: it freezes its source for
    /// the rest of the block, as for an `abs` binding (ADR-0016, ADR-0046 2.3).
    /// REQ-VIEW-0098: an `abs` payload never holds a fresh owner (`E1160`); `variant` names the
    /// payload in that diagnostic.
    pub(in crate::semantic) fn store_enum_payload(
        &mut self,
        variant: &str,
        payload_type: &TypeName,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if payload_type.reference_role == Some(Role::Abs) {
            let holder = format!("the `abs` payload of `{variant}`");
            self.reject_fresh_owner_in_view(payload_type, expression, holder)?;
            return self.register_view_borrow(expression, span);
        }
        self.reject_move_out_of_view(expression, span)?;
        let owns = payload_type.reference_role.is_none() && self.type_moves_on_store(payload_type);
        if owns {
            if payload_type.is_language_type("Arena") {
                self.ensure_given_arena_free(expression, span)?;
            }
            return self.take_part(expression, span, OwnershipCause::Payload);
        }
        Ok(())
    }
}
