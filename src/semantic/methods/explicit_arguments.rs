use crate::ast::{Argument, Role};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::dispatch::expression_span;

impl Analyzer {
    /// Orders the arguments of an explicit intrinsic form by its parameter names: all labelled
    /// (any order) or all positional, with the arity and label errors of the other intrinsics.
    pub(super) fn bind_explicit_arguments<'a>(
        &self,
        callee: &str,
        parameter_names: &[&str],
        arguments: &'a [Argument],
        span: SourceSpan,
    ) -> Result<Vec<&'a Argument>, SemanticError> {
        self.validate_intrinsic_shape(callee, arguments, parameter_names, span)?;
        if arguments.iter().all(|argument| argument.name.is_none()) {
            return Ok(arguments.iter().collect());
        }
        self.bind_named_intrinsic_arguments(callee, arguments, parameter_names, span)
    }

    /// REQ-OWN-0081: the role of the participant is written at the call, as for
    /// every argument, and the participant must satisfy it; any other role, or none, is `E1016`.
    /// REQ-OWN-0011: a participant that satisfies `ins` is lent, which a `case` guard being
    /// analysed is told.
    pub(super) fn require_written_role(
        &mut self,
        callee: &str,
        parameter: &str,
        argument: &Argument,
        role: Role,
    ) -> Result<(), SemanticError> {
        if argument.role.as_ref() == Some(&role) {
            let satisfied = match role {
                Role::Ins => self.is_exclusive_owner(&argument.expression),
                _ => self.is_readable_owner(&argument.expression),
            };
            if satisfied {
                if role == Role::Ins {
                    self.note_guard_intrinsic_loan(
                        &argument.expression,
                        expression_span(&argument.expression),
                    );
                }
                return Ok(());
            }
        }
        // An unknown name is reported as such before the role.
        self.visit_expression(&argument.expression)?;
        Err(SemanticError {
            kind: SemanticErrorKind::invalid_argument_role(callee, parameter),
            span: expression_span(&argument.expression),
        })
    }
}
