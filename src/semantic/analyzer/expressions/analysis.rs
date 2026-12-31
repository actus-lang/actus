use crate::ast::{BinaryOp, Expr, HeldType, LanguageEnum, TypeName, UnaryOp};
use crate::lexer::SourceSpan;

use super::super::errors::{ReturnFault, SemanticError, SemanticErrorKind};
use super::Analyzer;
use super::rules::{
    expected_unary_type, integer_literal, parse_integer_magnitude, unary_operator_name,
};
use super::{expression_span, try_type_mismatch};
use crate::semantic::analyzer::JudgedNode;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::types::canonical_type_name;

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
            Expr::Borrow { expression, .. } => {
                self.visit_operand_of_one_type(expression)?;
                self.validate_literal_without_type(expression)
            }
            Expr::Try { expression, span, .. } => self.visit_try_expression(expression, *span),
            Expr::Call { .. } => self.visit_call_expression(expression),
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
            Expr::Constructor { .. } => self.visit_constructor(expression),
            Expr::StructLit { name, type_arguments, resolved_type, fields, span, .. } => self
                .visit_struct_literal(name, type_arguments, resolved_type.as_ref(), fields, *span),
            Expr::FieldAccess { .. } | Expr::Index { .. } => self.visit_place_read(expression),
            Expr::Case { mode, subject, branches, reads, .. } => {
                self.visit_case_expression(*mode, subject, branches, JudgedNode::of(expression))?;
                self.validate_chosen_types(expression, *reads)
            }
            Expr::If { reads, .. } => {
                self.visit_if_expression(expression)?;
                self.validate_chosen_types(expression, *reads)
            }
            Expr::Integer { .. } | Expr::FloatLiteral { .. } | Expr::BoolLiteral { .. } => {
                self.visit_literal(expression)
            }
            Expr::StringLiteral { .. } => Ok(()),
        }
    }

    /// Judges a number or a truth that the program writes, by itself, and keeps it for the editor.
    fn visit_literal(&mut self, literal: &Expr) -> Result<(), SemanticError> {
        self.validate_typed_integer_literal(literal)?;
        if let Expr::FloatLiteral { value, suffix, span, .. } = literal {
            self.reject_restricted_float(*span)?;
            self.validate_typed_float_literal(value, suffix.as_deref(), *span)?;
        }
        self.record_literal_fact(literal);
        Ok(())
    }

    /// Visits a field read or an element read. REQ-CG-0050, REQ-CG-0079, REQ-OWN-0123: the read, the
    /// parts of its path and the base get their records here. Then the temporary that the path starts
    /// from ends (bug #128), and so do its views when a scalar is read, which holds none: REQ-VIEW-0099.
    fn visit_place_read(&mut self, expression: &Expr) -> Result<(), SemanticError> {
        let mark = self.next_borrow_id;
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
        self.settle(expression);
        self.release_read_temporary(expression);
        if self.has_scalar_type(expression) {
            self.end_temporary_view_borrows(mark, expression_span(expression));
        } else if Self::reads_temporary(expression) {
            self.nodes.read_borrows.insert(expression.id(), mark..self.next_borrow_id);
        }
        Ok(())
    }

    /// Visits `unary`, the operator `operator` applied to `operand`. REQ-CG-0079: the number that
    /// it computes is judged by its record.
    fn visit_unary_expression(
        &mut self,
        unary: &Expr,
        operator: UnaryOp,
        operand: &Expr,
    ) -> Result<(), SemanticError> {
        self.visit_unary_operand(operator, operand)?;
        self.validate_unary_operator(operator, operand)?;
        self.settle(unary);
        self.validate_unary_numbers(unary)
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

    /// Checks that `value` has the type `element` of the element that it is assigned to, or is a
    /// literal that names no type and is settled by the element.
    /// REQ-TYPE-0069: a cast, a computed value and a literal with a suffix have a type of their own.
    /// REQ-TYPE-0081
    pub(crate) fn validate_element_value(
        &self,
        element: &TypeName,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        if self.value_has_type(element, value) || literal_takes_type(&element.name, value) {
            return self.validate_expected_literal(value, element);
        }
        let (expected, found) = self.mismatched_type_names(element, value);
        Err(SemanticError {
            kind: SemanticErrorKind::IndexedElementTypeMismatch { expected, found },
            span: expression_span(value),
        })
    }

    /// The index is an integer of the language. REQ-CG-0079: it was judged before.
    fn validate_integer_index(&self, index: &Expr) -> Result<(), SemanticError> {
        if self.type_of(index).is_some_and(HeldType::is_integer) {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidIndexType { found: self.found_name(index) },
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
    /// REQ-OWN-0131: what the left side observes is still held then.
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
        let valid = visited.and_then(|()| {
            self.ensure_operand_held(*operator, left)?;
            self.validate_binary_operator(*operator, self.judged_operand(left), right)
        });
        self.expected_expression_type = expected;
        if valid.is_ok() && operator.is_comparison() {
            // The value that was made last ends first.
            self.release_read_operand(right, span);
            self.release_read_operand(left, span);
        }
        valid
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
        let held = self.type_of(expression);
        let valid = held.is_some_and(|held| match operator {
            UnaryOp::Negate => {
                held.is_integer() || held.is_float() || self.is_numeric_parameter_type(held)
            }
            UnaryOp::LogicalNot => held.is_bool(),
            UnaryOp::WrappingNegate | UnaryOp::BitwiseNot => held.is_integer(),
        });
        if valid {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: unary_operator_name(operator).to_owned(),
                parameter: "operand".to_owned(),
                expected: expected_unary_type(operator).to_owned(),
                found: self.found_name(expression),
            },
            span: expression_span(expression),
        })
    }

    fn visit_try_expression(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.visit_try_operand(expression)?;
        self.validate_try_expression(expression, span)?;
        self.reject_escaping_error(expression)?;
        self.consume_try_operand(expression, span)
    }

    /// Judges the operand of a `?`, which opens a `Result` and gives it no type. The error that a
    /// verb leaves with in `Err(k)?` is what `return Err(k);` says, so the message offers that.
    /// REQ-TYPE-0063, REQ-TYPE-0094
    fn visit_try_operand(&mut self, operand: &Expr) -> Result<(), SemanticError> {
        let returned = self.current_return_type_name.as_ref();
        let returns = returned.is_some_and(|ty| ty.language_enum() == Some(LanguageEnum::Result));
        let error = matches!(operand.ungrouped(),
            Expr::Constructor { enum_type: None, variant, .. } if variant == "Err");
        if error && returns {
            let span = operand.ungrouped().span();
            let kind = SemanticErrorKind::Return(ReturnFault::ErrorBeforeTry);
            return Err(SemanticError { kind, span });
        }
        self.visit_consumed_expression(operand)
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
        case: JudgedNode,
    ) -> Result<(), SemanticError> {
        self.visit_consumed_expression(subject)?;
        // Nothing gives an unsuffixed literal subject a type, so it is an `Int`.
        self.validate_default_integer_literal(subject)?;
        self.validate_case_patterns(mode, subject, branches, case)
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
        if !self.try_is_compatible(expression) {
            return Err(try_type_mismatch(span, self.mismatched_type_names(expected, expression)));
        }
        Ok(())
    }
}
