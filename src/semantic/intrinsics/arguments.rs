use std::collections::BTreeSet;

use crate::ast::{Argument, Role, lookup_call_intrinsic};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::{Analyzer, JudgedNode, expression_span};
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::resolutions::LanguageAction;

impl Analyzer {
    /// Binds the arguments of an intrinsic call to the parameters of its table, in parameter
    /// order, checks the role written for each against the role the table declares
    /// (REQ-OWN-0088), analyses each argument, and then requires the role of every participant
    /// given without one (REQ-OWN-0090), so that an error of the argument itself, such as a use
    /// after a move, keeps its place. REQ-CG-0090: what the call names is recorded before an argument
    /// is judged.
    pub(super) fn bind_intrinsic_arguments<'a>(
        &mut self,
        callee: &str,
        arguments: &'a [Argument],
        call: JudgedNode,
    ) -> Result<Vec<&'a Argument>, SemanticError> {
        let span = call.span;
        let kind = lookup_call_intrinsic(callee)
            .expect("intrinsic call should resolve before argument binding");
        let spec = kind.spec();
        self.validate_intrinsic_shape(callee, arguments, spec.parameters, span)?;
        let named = arguments.iter().any(|argument| argument.name.is_some());
        let bound = if named {
            self.bind_named_intrinsic_arguments(callee, arguments, spec.parameters, span)?
        } else {
            arguments.iter().collect()
        };
        if let Some(action) = LanguageAction::of_intrinsic(kind) {
            self.record_action(call.id, action, spec.parameters, arguments);
        }
        let roles = || bound.iter().zip(spec.parameters).zip(spec.roles);
        for ((argument, parameter), role) in roles() {
            if !waits_for_type(role.as_ref(), argument) {
                self.check_written_intrinsic_role(callee, parameter, role.as_ref(), argument)?;
            }
        }
        for argument in &bound {
            self.visit_expression(&argument.expression)?;
        }
        for ((argument, parameter), role) in roles() {
            if waits_for_type(role.as_ref(), argument) {
                self.check_written_intrinsic_role(callee, parameter, role.as_ref(), argument)?;
            }
            if role.is_some() && !self.scalar_value_fits(role.as_ref(), argument) {
                self.reject_unwritten_participant_role(callee, parameter, argument)?;
            }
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
            .collect::<BTreeSet<_>>();
        if unique_names.len() == arguments.len() {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::DuplicateArgument { name: "intrinsic parameter".to_owned() },
            span,
        })
    }

    /// REQ-OWN-0088: an intrinsic is a verb, and the role written at its call is the role the
    /// intrinsic table declares for the parameter (BUG-0265), checked as for a user verb (E1016). A
    /// participant offered in another role, such as a buffer written `ins` or `dat` where the
    /// intrinsic only observes it (`abs`), is rejected. A parameter without a role takes a scalar,
    /// which is a value (ADR-0126): written without a role, or as `abs`, `erg` or `dat`, it is a read
    /// of the value (REQ-COPY-0018); `ins` would ask the intrinsic to update the caller's binding in
    /// place, which no intrinsic does. REQ-COPY-0028: a scalar given to a parameter that observes
    /// it, such as the value of `copy`, is a value too, and `abs`, `erg` or `dat` written for it
    /// reads it.
    pub(in crate::semantic) fn check_written_intrinsic_role(
        &self,
        callee: &str,
        parameter: &str,
        declared: Option<&Role>,
        argument: &Argument,
    ) -> Result<(), SemanticError> {
        let fits = match (argument.role.as_ref(), declared) {
            (None, _) => true,
            (Some(written), None) => *written != Role::Ins,
            (Some(written), Some(declared)) if written == declared => true,
            _ => waits_for_type(declared, argument) && self.scalar_value_fits(declared, argument),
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
}

/// Whether only the type of the argument says if the role that the call writes for it fits: an
/// action that observes takes a value from `erg` and `dat` as well, and no participant. Every
/// other pair of roles is judged before the argument.
/// REQ-OWN-0088, REQ-COPY-0028
fn waits_for_type(declared: Option<&Role>, argument: &Argument) -> bool {
    declared == Some(&Role::Abs) && matches!(argument.role, Some(Role::Erg | Role::Dat))
}
