use crate::ast::{Argument, Role};
use crate::lexer::SourceSpan;

use super::super::analyzer::{Analyzer, JudgedNode};
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::expression_types::Handed;
use super::dispatch::expression_span;

impl Analyzer {
    /// REQ-OWN-0081: the explicit forms of the two intrinsics that had only the method form,
    /// `place(arena: ins a, value: v)` and `raw_slice(buffer: abs b, start: s, length: n)`. A
    /// verb of the same name in scope keeps precedence, so the form is an intrinsic only when no
    /// signature carries the name. `None` means the call is not one of them.
    pub(in crate::semantic) fn visit_explicit_intrinsic_form(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        call: JudgedNode,
    ) -> Option<Result<Handed, SemanticError>> {
        if self.signatures.contains_key(callee) {
            return None;
        }
        match callee {
            "place" => Some(self.visit_explicit_arena_place(arguments, call)),
            "raw_slice" => Some(self.visit_explicit_raw_slice(arguments, call.span)),
            _ => None,
        }
    }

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
            kind: SemanticErrorKind::InvalidArgumentRole {
                callee: callee.to_owned(),
                parameter: parameter.to_owned(),
            },
            span: expression_span(&argument.expression),
        })
    }
}
