use std::collections::HashSet;

use crate::ast::{Argument, Role, lookup_call_intrinsic};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, expression_span};
use super::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// Binds the arguments of an intrinsic call to the parameters of its table, in parameter
    /// order, and checks the role written for each against the role the table declares
    /// (REQ-OWN-0088).
    pub(super) fn bind_intrinsic_arguments<'a>(
        &self,
        callee: &str,
        arguments: &'a [Argument],
        span: SourceSpan,
    ) -> Result<Vec<&'a Argument>, SemanticError> {
        let spec = lookup_call_intrinsic(callee)
            .expect("intrinsic call should resolve before argument binding")
            .spec();
        self.validate_intrinsic_shape(callee, arguments, spec.parameters, span)?;
        let named = arguments.iter().any(|argument| argument.name.is_some());
        let bound = if named {
            self.bind_named_intrinsic_arguments(callee, arguments, spec.parameters, span)?
        } else {
            arguments.iter().collect()
        };
        for ((argument, parameter), role) in bound.iter().zip(spec.parameters).zip(spec.roles) {
            check_written_intrinsic_role(callee, parameter, role.as_ref(), argument)?;
        }
        Ok(bound)
    }

    pub(in crate::semantic) fn validate_intrinsic_shape(
        &self,
        callee: &str,
        arguments: &[Argument],
        parameter_names: &[&str],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if arguments.len() != parameter_names.len() {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        let named = arguments.iter().any(|argument| argument.name.is_some());
        let positional = arguments.iter().any(|argument| argument.name.is_none());
        if named && positional {
            return Err(SemanticError {
                kind: SemanticErrorKind::MixedArgumentModes { callee: callee.to_owned() },
                span,
            });
        }
        Ok(())
    }

    pub(in crate::semantic) fn bind_named_intrinsic_arguments<'a>(
        &self,
        callee: &str,
        arguments: &'a [Argument],
        parameter_names: &[&str],
        span: SourceSpan,
    ) -> Result<Vec<&'a Argument>, SemanticError> {
        self.validate_named_intrinsic_arguments(callee, arguments, parameter_names, span)?;
        let mut ordered = Vec::with_capacity(parameter_names.len());
        for parameter_name in parameter_names {
            let Some(argument) =
                arguments.iter().find(|argument| argument.name.as_deref() == Some(*parameter_name))
            else {
                return Err(SemanticError {
                    kind: SemanticErrorKind::UnknownParameter {
                        callee: callee.to_owned(),
                        name: parameter_name.to_string(),
                    },
                    span,
                });
            };
            ordered.push(argument);
        }
        Ok(ordered)
    }

    fn validate_named_intrinsic_arguments(
        &self,
        callee: &str,
        arguments: &[Argument],
        parameter_names: &[&str],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if let Some(name) = arguments.iter().find_map(|argument| {
            argument.name.as_deref().filter(|name| !parameter_names.contains(name))
        }) {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownParameter {
                    callee: callee.to_owned(),
                    name: name.to_owned(),
                },
                span,
            });
        }
        let unique_names = arguments
            .iter()
            .filter_map(|argument| argument.name.as_deref())
            .collect::<HashSet<_>>();
        if unique_names.len() == arguments.len() {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::DuplicateArgument { name: "intrinsic parameter".to_owned() },
            span,
        })
    }
}

/// REQ-OWN-0088: an intrinsic is a verb, and the role written at its call is the role the
/// intrinsic table declares for the parameter (BUG-0265), checked as for a user verb (E1016). A
/// participant offered in another role, such as a buffer written `ins` or `dat` where the
/// intrinsic only observes it (`abs`), is rejected. A parameter without a role takes a scalar,
/// which is a value (ADR-0126): written without a role, or as `abs`, `erg` or `dat`, it is a read
/// of the value (REQ-COPY-0018); `ins` would ask the intrinsic to update the caller's binding in
/// place, which no intrinsic does. An unwritten role keeps the checks of each intrinsic.
pub(super) fn check_written_intrinsic_role(
    callee: &str,
    parameter: &str,
    declared: Option<&Role>,
    argument: &Argument,
) -> Result<(), SemanticError> {
    let fits = match (argument.role.as_ref(), declared) {
        (None, _) => true,
        (Some(written), Some(declared)) => written == declared,
        (Some(written), None) => *written != Role::Ins,
    };
    if fits {
        return Ok(());
    }
    Err(SemanticError {
        kind: SemanticErrorKind::InvalidArgumentRole {
            callee: callee.to_owned(),
            parameter: parameter.to_owned(),
        },
        span: expression_span(&argument.expression),
    })
}
