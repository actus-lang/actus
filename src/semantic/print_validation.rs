use crate::ast::{Argument, Expr, NodeId, Role, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, JudgedNode, expression_span};
use super::console_form::console_label;
use super::errors::{SemanticError, SemanticErrorKind};
use super::resolutions::{ConsoleForm, ConsoleStream, LanguageAction};

impl Analyzer {
    /// REQ-STD-0004: `print`, `eprint`, `println` and `eprintln` check the label against the
    /// type of the value alike; REQ-STD-0003: the call has no value; REQ-STD-0009: `byte:`
    /// takes a `u8` value and the call writes its decimal number, so the position settles an
    /// unsuffixed literal that it receives (REQ-TYPE-0063).
    pub(crate) fn validate_print(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        call: JudgedNode,
    ) -> Result<(), SemanticError> {
        let span = call.span;
        self.reject_output_call_value(callee, span)?;
        self.record_console_action(callee, arguments, call.id);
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
        // `byte:` names the type of the value it receives.
        let byte = (label == Some("byte")).then(|| {
            TypeName::builtin("u8", Vec::new(), None, expression_span(&argument.expression))
        });
        self.visit_expression_with_expected(&argument.expression, byte.as_ref())?;
        self.check_written_output_role(callee, argument)?;
        if label.is_some() && argument.expression.ungrouped().arms_always_leave() {
            // Every arm leaves, so the call is never made.
            return Ok(());
        }
        if label == Some("byte") {
            let written = matches!(argument.expression, Expr::Integer { suffix: None, .. });
            let held = self.type_of(&argument.expression);
            return match written || held.is_some_and(|held| held.is_language_type("u8")) {
                true => Ok(()),
                false => Err(invalid_print_argument(callee, "byte", &argument.expression)),
            };
        }
        self.validate_print_value(callee, label, &argument.expression)?;
        match label {
            Some(_) => Ok(()),
            None => self.reject_unlabelled_print(callee, &argument.expression, span),
        }
    }

    /// REQ-STD-0004: checks the type of the value against its label, `value:` and no label take
    /// every kind of value that a label names. A number wider than 64 bits is no value that the
    /// console writes (`E1139`).
    /// REQ-TYPE-0086, REQ-CG-0079
    fn validate_print_value(
        &self,
        callee: &str,
        label: Option<&str>,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let held = self.type_of(expression);
        let kind = held.and_then(console_label);
        let fits = match label {
            None | Some("value") => kind.is_some(),
            Some(label) => kind == Some(label),
        };
        match held {
            _ if fits => Ok(()),
            Some(held) if held.is_integer() && matches!(label, Some("int" | "value")) => {
                Err(SemanticError {
                    kind: SemanticErrorKind::PrintIntegerTooWide {
                        callee: callee.to_owned(),
                        type_name: self.held_name(Some(held), expression.span()),
                    },
                    span: expression_span(expression),
                })
            }
            _ => Err(invalid_print_argument(callee, label.unwrap_or("value"), expression)),
        }
    }

    fn validate_print_format(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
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
        if !self.type_of(&format.expression).is_some_and(|held| held.is_language_type("String")) {
            return Err(invalid_print_argument(callee, "format", &format.expression));
        }
        self.validate_print_value(callee, value.name.as_deref(), &value.expression)
    }
}

impl Analyzer {
    /// REQ-CG-0091: records the console action that `callee` names with the labels of `arguments`.
    /// Labels that no form has are rejected, so there is no action to record.
    fn record_console_action(&mut self, callee: &str, arguments: &[Argument], call: NodeId) {
        let labels = arguments.iter().map(|argument| argument.name.as_deref()).collect::<Vec<_>>();
        let Some(form) = ConsoleForm::of_labels(&labels) else { return };
        let error = matches!(callee, "eprint" | "eprintln");
        let stream = if error { ConsoleStream::Error } else { ConsoleStream::Output };
        let newline = matches!(callee, "println" | "eprintln");
        let action = LanguageAction::Print { stream, newline, form };
        self.record_action(call, action, &[], arguments);
    }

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
                    self.type_of(&argument.expression).and_then(console_label),
                    Some("string" | "buffer")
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

fn invalid_print_argument(callee: &str, parameter: &str, expression: &Expr) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidIntrinsicArgument {
            callee: callee.to_owned(),
            parameter: parameter.to_owned(),
        },
        span: expression_span(expression),
    }
}
