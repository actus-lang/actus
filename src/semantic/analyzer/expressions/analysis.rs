use crate::ast::{BinaryOp, CaseBody, EnumPayload, Expr, TypeName, UnaryOp, primitive_type};
use crate::lexer::SourceSpan;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::operator_validation::operand_type_error;
use super::Analyzer;
use super::rules::{
    cast_literal_fits, cast_operand_literal, equality_types_match, expected_unary_type,
    integer_literal, is_cast_integer_type, is_integer_primitive, is_integer_type_name,
    is_unsigned_integer_type_name, parse_integer_magnitude, relational_types_match,
    type_names_match, unary_operator_name,
};
use super::{canonical_type_name, expression_span, try_type_mismatch};
use crate::semantic::calls::shapes::integer_literal_takes_type;

impl Analyzer {
    /// REQ-CG-0055: a literal that the expected type gave no integer type is recorded as an `Int`.
    pub(crate) fn visit_expression_with_expected(
        &mut self,
        expression: &Expr,
        expected: Option<&crate::ast::TypeName>,
    ) -> Result<(), SemanticError> {
        let previous = self.expected_expression_type.take();
        self.expected_expression_type = expected.cloned();
        let result = self.visit_expression(expression);
        let result = result.and_then(|()| {
            if let Some(expected) = expected {
                self.validate_expected_literal(expression, expected)?;
                self.validate_void_expression(expression, expected)?;
            } else {
                self.validate_default_integer_literal(expression)?;
            }
            // A literal that the place gave no integer type is an `Int`.
            self.settle_literal(expression, None);
            Ok(())
        });
        self.expected_expression_type = previous;
        result
    }

    /// REQ-CG-0055: a literal that is cast is recorded with the type of the cast.
    pub(super) fn visit_expression_node(
        &mut self,
        expression: &Expr,
        dropped: bool,
    ) -> Result<(), SemanticError> {
        match expression {
            Expr::BoolLiteral { value, span, .. } => self.visit_bool_literal(*value, *span),
            Expr::BufferLiteral { length, .. } => self.visit_buffer_literal(length),
            Expr::Identifier { name, span, .. } => self.visit_identifier(name, *span),
            Expr::Binary { left, operator, right, span, .. } => {
                self.visit_binary_expression((left, right), operator, *span)
            }
            Expr::Grouping { expression, .. } => self.visit_grouped_expression(expression, dropped),
            Expr::Unary { operator, expression: operand, .. } => {
                self.visit_unary_expression(expression, *operator, operand)
            }
            Expr::Cast { expression, target, span, .. } => {
                self.visit_consumed_expression(expression)?;
                self.validate_primitive_cast(expression, target, *span)?;
                // A literal that is cast takes the type of the cast.
                self.settle_literal(expression, Some(target));
                Ok(())
            }
            Expr::Borrow { expression, .. } => self.visit_operand_of_one_type(expression),
            Expr::Try { expression, span, .. } => self.visit_try_expression(expression, *span),
            Expr::Call { .. } => self.visit_call_expression(expression),
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
            Expr::Constructor { enum_type, variant, arguments, parentheses, span, id } => {
                let written = parentheses.then_some(arguments.as_slice());
                self.validate_enum_constructor(enum_type, variant, written, (*span, *id))
            }
            Expr::StructLit { name, type_arguments, resolved_type, fields, span, .. } => self
                .visit_struct_literal(name, type_arguments, resolved_type.as_ref(), fields, *span),
            Expr::FieldAccess { .. } | Expr::Index { .. } => self.visit_place_read(expression),
            Expr::Case { mode, subject, branches, span, reads, .. } => {
                self.visit_case_expression(*mode, subject, branches, *span)?;
                self.validate_chosen_types(expression, *reads)
            }
            Expr::If { reads, .. } => {
                self.visit_if_expression(expression)?;
                self.validate_chosen_types(expression, *reads)
            }
            Expr::Integer { value, suffix, span, .. } => {
                self.validate_typed_integer_literal(expression)?;
                self.record_literal_fact("integer", value, suffix, *span);
                Ok(())
            }
            Expr::FloatLiteral { value, suffix, span, .. } => {
                self.reject_restricted_float(*span)?;
                self.validate_typed_float_literal(value, suffix.as_deref(), *span)?;
                self.record_literal_fact("float", value, suffix, *span);
                Ok(())
            }
            Expr::StringLiteral { .. } => Ok(()),
        }
    }

    /// Visits a field read or an element read, and records the release of
    /// the call the path starts from when it is a temporary (bug #128).
    /// REQ-CG-0050: the parts of the path get their records here. REQ-OWN-0123: so is the base.
    fn visit_place_read(&mut self, expression: &Expr) -> Result<(), SemanticError> {
        match expression {
            Expr::FieldAccess { object, field, span, .. } => {
                self.visit_field_access(object, field, *span)?
            }
            Expr::Index { target, index, .. } => {
                self.visit_consumed_expression(target)?;
                self.visit_consumed_expression(index)?;
                self.ensure_container_held(target)?;
                self.validate_index_access(target, index)?;
            }
            _ => return Ok(()),
        }
        if let Expr::FieldAccess { object, .. } = expression {
            // The object was judged as a part of the path that is read.
            self.record_read_path(object);
        }
        self.release_read_temporary(expression);
        Ok(())
    }

    /// Visits `unary`, the operator `operator` applied to `operand`.
    fn visit_unary_expression(
        &mut self,
        unary: &Expr,
        operator: UnaryOp,
        operand: &Expr,
    ) -> Result<(), SemanticError> {
        self.visit_unary_operand(operator, operand)?;
        self.validate_unary_operator(operator, operand)?;
        self.validate_typed_integer_expression(unary)
    }

    fn visit_bool_literal(&mut self, value: bool, span: SourceSpan) -> Result<(), SemanticError> {
        let value = if value { "true" } else { "false" };
        self.record_literal_fact("boolean", value, &None, span);
        Ok(())
    }

    pub(crate) fn record_literal_fact(
        &mut self,
        kind: &'static str,
        value: &str,
        suffix: &Option<String>,
        span: SourceSpan,
    ) {
        if self.model.literal_facts.iter().any(|fact| fact.span == span) {
            return;
        }
        let type_name = suffix.clone().or_else(|| {
            (kind == "float")
                .then(|| "f64".to_owned())
                .or_else(|| (kind == "boolean").then(|| "Bool".to_owned()))
        });
        self.model.literal_facts.push(super::super::model::LiteralFact {
            span,
            kind,
            value: value.to_owned(),
            suffix: suffix.clone(),
            type_name,
        });
    }

    /// REQ-TYPE-0004, REQ-TYPE-0005: an indexed place keeps the element type and capacity.
    pub(crate) fn validate_index_access(
        &self,
        target: &Expr,
        index: &Expr,
    ) -> Result<TypeName, SemanticError> {
        let target_type = self.place_type(target).ok_or_else(|| SemanticError {
            kind: SemanticErrorKind::NonIndexableTarget { found: "unknown".to_owned() },
            span: expression_span(target),
        })?;
        if target_type.name == "Buffer" && target_type.arguments.is_empty() {
            self.validate_default_integer_literal(index)?;
            self.validate_integer_index(index)?;
            return Ok(TypeName::builtin("u8", Vec::new(), None, expression_span(index)));
        }
        if target_type.name != "Array" || target_type.arguments.len() != 2 {
            return Err(SemanticError {
                kind: SemanticErrorKind::NonIndexableTarget {
                    found: canonical_type_name(&target_type),
                },
                span: expression_span(target),
            });
        }
        self.validate_integer_index(index)?;
        self.validate_constant_index(index, &target_type.arguments[1])?;
        Ok(target_type.arguments[0].clone())
    }

    /// Checks that `value` has the type of the element at `target[index]`, or is a literal that
    /// names no type and is settled by the element.
    /// REQ-TYPE-0069: a cast, a computed value and a literal with a suffix have a type of their own.
    pub(crate) fn validate_index_value(
        &self,
        target: &Expr,
        index: &Expr,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let element = self.validate_index_access(target, index)?;
        let found = self.expression_type_name(value).unwrap_or_else(|| "unknown".to_owned());
        let expected = canonical_type_name(&element);
        if type_names_match(&expected, &found) || integer_literal_takes_type(&element.name, value) {
            return self.validate_expected_literal(value, &element);
        }
        Err(SemanticError {
            kind: SemanticErrorKind::IndexedElementTypeMismatch { expected, found },
            span: expression_span(value),
        })
    }

    fn validate_integer_index(&self, index: &Expr) -> Result<(), SemanticError> {
        let found = self.expression_type_name(index).unwrap_or_else(|| "unknown".to_owned());
        if found == "Int"
            || matches!(found.as_str(), "Usize")
            || primitive_type(&found).is_some_and(is_integer_primitive)
        {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidIndexType { found },
            span: expression_span(index),
        })
    }

    /// REQ-TYPE-0006: a constant index outside the declared capacity is rejected.
    /// REQ-CG-0066: the index of an instance is judged where it is reached.
    fn validate_constant_index(
        &self,
        index: &Expr,
        capacity: &TypeName,
    ) -> Result<(), SemanticError> {
        if self.accepted {
            return Ok(());
        }
        let Some((literal, negative)) = integer_literal(index) else { return Ok(()) };
        let Some(capacity) = capacity.name.parse::<u128>().ok() else { return Ok(()) };
        let magnitude = parse_integer_magnitude(&literal).unwrap_or(u128::MAX);
        if negative || magnitude >= capacity {
            return Err(SemanticError {
                kind: SemanticErrorKind::IndexOutOfBounds {
                    index: if negative { format!("-{literal}") } else { literal },
                    capacity: capacity.to_string(),
                },
                span: expression_span(index),
            });
        }
        Ok(())
    }

    fn visit_buffer_literal(&mut self, length: &Expr) -> Result<(), SemanticError> {
        self.visit_consumed_expression(length)?;
        self.require_buffer_length(length)
    }

    fn visit_identifier(&self, name: &str, span: SourceSpan) -> Result<(), SemanticError> {
        match self.participant(name, span)? {
            Some(index) => self.ensure_readable(index, name, span),
            None => Ok(()),
        }
    }

    /// REQ-TYPE-0036: the `Bool` that a comparison is to yield is not expected of its operands.
    /// REQ-CLEAN-0101: a comparison reads its operands, so what nothing holds ends after it.
    fn visit_binary_expression(
        &mut self,
        (left, right): (&Expr, &Expr),
        operator: &BinaryOp,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let expected = self.expected_expression_type.clone();
        self.expected_expression_type = expected.clone().filter(|_| !operator.is_comparison());
        let visited = self.visit_operand_of_one_type(left).and_then(|()| {
            if operator.is_logical() {
                self.visit_conditional_operand(right)
            } else {
                self.visit_operand_of_one_type(right)
            }
        });
        let valid = visited.and_then(|()| self.validate_binary_operator(*operator, left, right));
        self.expected_expression_type = expected;
        if valid.is_ok() && operator.is_comparison() {
            // The value that was made last ends first.
            self.release_read_operand(right, span);
            self.release_read_operand(left, span);
        }
        valid
    }

    pub(in crate::semantic::analyzer) fn validate_binary_operator(
        &self,
        operator: BinaryOp,
        left: &Expr,
        right: &Expr,
    ) -> Result<(), SemanticError> {
        let left_type = self.expression_type_name(left).unwrap_or_else(|| "unknown".to_owned());
        let right_type = self.expression_type_name(right).unwrap_or_else(|| "unknown".to_owned());
        let integer_operands =
            is_integer_type_name(&left_type) && is_integer_type_name(&right_type);
        // Comparisons of two integers follow the arithmetic rule (ADR-0120).
        if operator.requires_same_operand_type() || (operator.is_comparison() && integer_operands) {
            return self.validate_same_type_operands(operator, left, right);
        }
        let literal_shift_count = self.validate_literal_shift_count(operator, right, &left_type)?;
        let valid = if literal_shift_count {
            true
        } else if operator.is_relational() {
            relational_types_match(&left_type, &right_type)
        } else if matches!(operator, BinaryOp::Equals | BinaryOp::NotEquals) {
            equality_types_match(&left_type, &right_type)
                || self.enum_equality_types_match(&left_type, &right_type)
        } else if matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr) {
            left_type == "Bool" && right_type == "Bool"
        } else {
            // Only shifts remain: any integer value, an unsigned count.
            is_integer_type_name(&left_type) && is_unsigned_integer_type_name(&right_type)
        };
        if valid {
            self.validate_constant_operator(operator, left, right, &left_type)?;
            return Ok(());
        }
        Err(operand_type_error(operator, left, right, &left_type, &right_type))
    }

    fn enum_equality_types_match(&self, left: &str, right: &str) -> bool {
        if left != right {
            return false;
        }
        let base_name = left.split('[').next().unwrap_or(left);
        self.enum_types.get(base_name).is_some_and(|definition| {
            definition.variants.iter().all(|variant| matches!(variant.payload, EnumPayload::Unit))
        })
    }

    /// REQ-TYPE-0075: `-` acts on a number. REQ-TYPE-0077: an operand that leaves hands nothing
    /// over.
    fn validate_unary_operator(
        &self,
        operator: UnaryOp,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if expression.always_leaves() {
            return Ok(());
        }
        let operand_type =
            self.expression_type_name(expression).unwrap_or_else(|| "unknown".to_owned());
        let valid = match operator {
            UnaryOp::Negate => {
                is_integer_type_name(&operand_type)
                    || matches!(operand_type.as_str(), "f32" | "f64")
                    || self.is_numeric_parameter(&operand_type)
            }
            UnaryOp::WrappingNegate => is_integer_type_name(&operand_type),
            UnaryOp::LogicalNot => operand_type == "Bool",
            UnaryOp::BitwiseNot => is_integer_type_name(&operand_type),
        };
        if valid {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: unary_operator_name(operator).to_owned(),
                parameter: "operand".to_owned(),
                expected: expected_unary_type(operator).to_owned(),
                found: operand_type,
            },
            span: expression_span(expression),
        })
    }

    fn visit_try_expression(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.visit_consumed_expression(expression)?;
        self.validate_try_expression(expression, span)?;
        self.reject_escaping_error(expression)?;
        self.consume_try_operand(expression, span)
    }

    fn visit_struct_literal(
        &mut self,
        name: &str,
        type_arguments: &[crate::ast::TypeName],
        resolved_type: Option<&crate::ast::TypeName>,
        fields: &[crate::ast::StructFieldInit],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.pack_types.contains_key(name) {
            self.validate_pack_literal(name, fields, span)
        } else {
            self.validate_struct_literal(name, type_arguments, resolved_type, fields, span)
        }
    }

    fn visit_field_access(
        &mut self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        // The type that the field is expected to have is not the type of the value it is read from.
        let expected = self.expected_expression_type.take();
        // The type of a call is known once the call is analysed.
        let result = self
            .visit_field_read_object(object)
            .and_then(|()| self.validate_field_access(object, field, span))
            .and_then(|()| self.ensure_indexed_path_readable(object))
            .and_then(|()| self.ensure_field_access_readable(object, field, span));
        self.expected_expression_type = expected;
        result
    }

    /// REQ-TYPE-0035: an integer literal in the subject fits its type.
    fn visit_case_expression(
        &mut self,
        mode: crate::ast::CaseMode,
        subject: &Expr,
        branches: &[crate::ast::CaseBranch],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.visit_consumed_expression(subject)?;
        // Nothing gives an unsuffixed literal subject a type, so it is an `Int`.
        self.validate_default_integer_literal(subject)?;
        self.validate_case_patterns(mode, subject, branches, span)
    }

    fn validate_try_expression(
        &self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(expected) = self.current_return_type_name.as_ref() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::TypeMismatch {
                    callee: "?".to_owned(),
                    parameter: "return type".to_owned(),
                    expected: "Result[T, E]".to_owned(),
                    found: "no return type".to_owned(),
                },
                span,
            });
        };
        let Some(operand) = self.enum_type_application(expression) else {
            let found = self.expression_type_name(expression);
            return Err(try_type_mismatch(span, expected, found.as_deref().unwrap_or("unknown")));
        };
        if !self.try_is_compatible(expression) {
            return Err(try_type_mismatch(span, expected, &canonical_type_name(&operand)));
        }
        Ok(())
    }

    /// A cast is between integer types, and a written literal fits the target.
    /// REQ-CG-0066: the operand that an instance is made of is judged where the cast is reached.
    fn validate_primitive_cast(
        &self,
        expression: &Expr,
        target: &TypeName,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let source = self.expression_type_name(expression).unwrap_or_else(|| "unknown".to_owned());
        if !is_cast_integer_type(&source) || !is_cast_integer_type(&target.name) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidPrimitiveCast {
                    source,
                    target: target.name.clone(),
                },
                span,
            });
        }
        if !self.accepted
            && let Some((literal, negative)) = cast_operand_literal(expression)
            && !cast_literal_fits(&literal, negative, &target.name)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::PrimitiveCastOutOfRange {
                    target: target.name.clone(),
                    literal: if negative { format!("-{literal}") } else { literal },
                },
                span: expression_span(expression),
            });
        }
        Ok(())
    }
}

/// The type of the value of the arm `body` of a `case`: its expression, or what ends its
/// block as the value of the block ([`Analyzer::block_value`]).
/// REQ-TYPE-0019, REQ-OWN-0111
pub(crate) fn case_branch_type(analyzer: &Analyzer, body: &CaseBody) -> Option<String> {
    match body {
        body if body.always_leaves() => None,
        CaseBody::Expression(expression) => analyzer.expression_type_name(expression),
        CaseBody::Block(block) => analyzer.block_value_type_name(block),
    }
}
