use crate::ast::{Argument, BuiltinType, Expr, PrimitiveType, Role, primitive_type};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, expression_span};
use super::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-STD-0004: `print`, `eprint`, `println` and `eprintln` check the label against the
    /// type of the value alike; REQ-STD-0003: the call has no value; REQ-STD-0009: `byte:`
    /// takes a `u8` value and the call writes its decimal number.
    pub(crate) fn validate_print(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        self.reject_output_call_value(callee, span)?;
        if arguments.len() == 2 {
            return self.validate_print_format(callee, arguments, span);
        }
        if arguments.len() != 1 {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        let argument = &arguments[0];
        let label = argument.name.as_deref();
        if let Some(label) = label
            && !matches!(label, "value" | "string" | "int" | "byte" | "bool" | "buffer")
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownParameter {
                    callee: callee.to_owned(),
                    name: label.to_owned(),
                },
                span: expression_span(&argument.expression),
            });
        }
        self.visit_expression(&argument.expression)?;
        self.check_written_output_role(callee, argument)?;
        if label.is_some() && argument.expression.ungrouped().arms_always_leave() {
            // Every arm leaves, so the call is never made.
            return Ok(true);
        }
        if label == Some("byte") {
            // `byte:` takes a `u8` value; only a bare integer literal is
            // accepted without that type.
            let is_u8 = self.expression_type_name(&argument.expression).as_deref() == Some("u8");
            let is_bare_literal = matches!(argument.expression, Expr::Integer { suffix: None, .. });
            if is_u8 {
                return Ok(true);
            }
            if !is_bare_literal {
                return Err(invalid_print_argument(callee, "byte", &argument.expression));
            }
            let span = expression_span(&argument.expression);
            let byte = crate::ast::TypeName::builtin("u8", Vec::new(), None, span);
            self.validate_expected_literal(&argument.expression, &byte)?;
        } else {
            self.validate_default_integer_literal(&argument.expression)?;
        }
        if label == Some("int") {
            return self.validate_print_integer(callee, &argument.expression);
        }
        self.validate_print_value_type(callee, label, &argument.expression, span)
    }

    /// REQ-STD-0004: checks the type of the value against its label; REQ-STD-0017: an
    /// unlabelled console call is reported with `E1021`.
    fn validate_print_value_type(
        &self,
        callee: &str,
        label: Option<&str>,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let value_type = self
            .expression_type(expression)
            .ok_or_else(|| invalid_print_argument(callee, label.unwrap_or("value"), expression))?;
        validate_print_type(callee, label, value_type, expression)?;
        if label.is_none() {
            self.reject_unlabelled_print(callee, expression, span)?;
        }
        Ok(true)
    }

    /// `int:` takes a value of any integer type up to 64 bits wide.
    fn validate_print_integer(
        &self,
        callee: &str,
        expression: &Expr,
    ) -> Result<bool, SemanticError> {
        let type_name = self.expression_type_name(expression);
        let width = match type_name.as_deref() {
            Some("Int") => Some(32),
            Some(name) => match primitive_type(name) {
                Some(PrimitiveType::Integer { width, .. }) => Some(width),
                _ => None,
            },
            None => None,
        };
        match width {
            Some(width) if width > 64 => Err(SemanticError {
                kind: SemanticErrorKind::PrintIntegerTooWide {
                    callee: callee.to_owned(),
                    type_name: type_name.unwrap_or_default(),
                },
                span: expression_span(expression),
            }),
            Some(_) => Ok(true),
            None if self.expression_type(expression) == Some(BuiltinType::Int) => Ok(true),
            None => Err(invalid_print_argument(callee, "int", expression)),
        }
    }

    fn validate_print_format(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let format = &arguments[0];
        let value = &arguments[1];
        if format.name.as_deref() != Some("format")
            || value.name.as_deref() != Some("int") && value.name.as_deref() != Some("bool")
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "format".to_owned(),
                },
                span,
            });
        }
        self.visit_expression(&format.expression)?;
        self.visit_expression(&value.expression)?;
        self.check_written_output_role(callee, format)?;
        self.check_written_output_role(callee, value)?;
        self.validate_default_integer_literal(&value.expression)?;
        if self.expression_type(&format.expression) != Some(BuiltinType::String) {
            return Err(invalid_print_argument(callee, "format", &format.expression));
        }
        if value.name.as_deref() == Some("int") {
            return self.validate_print_integer(callee, &value.expression);
        }
        let value_type = self.expression_type(&value.expression).ok_or_else(|| {
            invalid_print_argument(
                callee,
                value.name.as_deref().unwrap_or("value"),
                &value.expression,
            )
        })?;
        validate_print_type(callee, value.name.as_deref(), value_type, &value.expression)
    }
}

impl Analyzer {
    /// REQ-OWN-0088: the role written for the value of a console call (BUG-0265). A `String` or a
    /// `Buffer` it writes (`string:`, `buffer:`, `format:`, or an unlabelled one) is a participant
    /// the call only observes, so a written role is `abs`; a scalar is a value and carries no role
    /// (ADR-0126), so only `ins` is refused for it. REQ-OWN-0090: a `String` or `Buffer` binding
    /// written with a label is a participant and writes `abs`.
    fn check_written_output_role(
        &self,
        callee: &str,
        argument: &Argument,
    ) -> Result<(), SemanticError> {
        let label = argument.name.as_deref();
        let observed = matches!(label, Some("string" | "buffer" | "format"))
            || matches!(label, None | Some("value"))
                && matches!(
                    self.expression_type(&argument.expression),
                    Some(BuiltinType::String | BuiltinType::Buffer)
                );
        let declared = observed.then_some(Role::Abs);
        let parameter = label.unwrap_or("value");
        self.check_written_intrinsic_role(callee, parameter, declared.as_ref(), argument)?;
        // An unlabelled value is `E1021` first, whose fix names the label.
        if observed && label.is_some() {
            self.reject_unwritten_participant_role(callee, parameter, argument)?;
        }
        Ok(())
    }
}

fn validate_print_type(
    callee: &str,
    label: Option<&str>,
    value_type: BuiltinType,
    expression: &Expr,
) -> Result<bool, SemanticError> {
    if label == Some("int") && value_type != BuiltinType::Int {
        return Err(invalid_print_argument(callee, "int", expression));
    }
    if label == Some("string") && value_type != BuiltinType::String {
        return Err(invalid_print_argument(callee, "string", expression));
    }
    if label == Some("bool") && value_type != BuiltinType::Bool {
        return Err(invalid_print_argument(callee, "bool", expression));
    }
    if label == Some("buffer") && value_type != BuiltinType::Buffer {
        return Err(invalid_print_argument(callee, "buffer", expression));
    }
    let is_non_scalar_value = matches!(
        value_type,
        BuiltinType::String | BuiltinType::Buffer | BuiltinType::Array | BuiltinType::Map
    );
    if label == Some("byte") && is_non_scalar_value {
        return Err(invalid_print_argument(callee, "byte", expression));
    }
    if !matches!(
        value_type,
        BuiltinType::Int | BuiltinType::String | BuiltinType::Bool | BuiltinType::Buffer
    ) {
        return Err(invalid_print_argument(callee, label.unwrap_or("value"), expression));
    }
    Ok(true)
}

fn invalid_print_argument(callee: &str, parameter: &str, expression: &Expr) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidIntrinsicArgument {
            callee: callee.to_owned(),
            parameter: parameter.to_owned(),
        },
        span: expression_span(expression),
    }
}
