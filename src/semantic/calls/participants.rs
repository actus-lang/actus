//! Which arguments of a call write a role (ADR-0151). A participant is a value
//! whose state the action can change or observe: a binding of a type that is
//! not the type of a value, or a field or element place of one. It writes its role at
//! every call, of a verb and of an intrinsic alike. A scalar (ADR-0126) and a `String`
//! (ADR-0156) are values: reading one copies a machine word, so it needs no role for a
//! parameter that observes it, owns it or takes it over.

use crate::ast::{
    Argument, ArgumentRoleResolution, Expr, HeldType, Role, names_scalar_type, names_value_type,
};

use super::shapes::argument_span;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-OWN-0089, REQ-OWN-0091: whether the expression names a participant:
    /// a binding, or a field or element place of one, whose type is not
    /// that of a value and which is not a fresh owned value. The argument's own type
    /// decides; a type parameter is not known to be one, so a binding of
    /// type `T` is a participant. REQ-OWN-0138: a binding that the analysis made
    /// for a value of the statement names nobody.
    pub(in crate::semantic) fn names_participant(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Grouping { expression, .. } => self.names_participant(expression),
            Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } => {
                self.root_binding_index(expression).is_some()
                    && !self.is_fresh_owned_value(expression)
                    && !self.reads_step_of_fresh_value(expression)
                    && self.type_of(expression).is_some_and(|held| !self.is_value_type(held))
            }
            _ => false,
        }
    }

    /// Whether the type is one of a value, a scalar or a `String`, or a type parameter that only a
    /// number can be given for. No owner releases a value.
    /// REQ-COPY-0032, REQ-COPY-0034, REQ-TYPE-0081, REQ-OWN-0132, REQ-OWN-0135
    pub(in crate::semantic) fn is_value_type(&self, held: HeldType) -> bool {
        held.language_name().is_some_and(names_value_type) || self.is_numeric_parameter_type(held)
    }

    /// Whether the type is a scalar, or a type parameter that only a number can be given for.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn is_scalar_type(&self, held: HeldType) -> bool {
        held.language_name().is_some_and(names_scalar_type) || self.is_numeric_parameter_type(held)
    }

    /// Whether the expression has the type of a value: a binding of one, a field or element of
    /// one, a literal, an operator expression or a call that returns one.
    pub(in crate::semantic) fn has_value_type(&self, expression: &Expr) -> bool {
        self.type_of(expression).is_some_and(|held| self.is_value_type(held))
    }

    /// REQ-COPY-0028, REQ-COPY-0029, REQ-COPY-0034: whether an argument reads its value for the parameter: the
    /// parameter observes, owns or takes over the value (`abs`, `erg`, `dat`,
    /// or no role for an intrinsic's parameter that takes a value), and the call writes no
    /// role or one of those three. Each of them copies the value and leaves
    /// the caller's binding as it was (REQ-COPY-0018, REQ-COPY-0019). `ins`
    /// updates the caller's binding in place and stays explicit.
    pub(in crate::semantic) fn value_fits(
        &self,
        declared: Option<&Role>,
        argument: &Argument,
    ) -> bool {
        reads_value(declared)
            && reads_value(argument.role.as_ref())
            && self.has_value_type(&argument.expression)
    }

    /// REQ-OWN-0089, REQ-OWN-0090: rejects a participant given without a
    /// written role with `E1016`, at the call of a verb, a role method and an
    /// intrinsic alike. An inferred role (ADR-0060) counts as written; only a
    /// binding of a value is inferred (REQ-VIEW-0083).
    pub(in crate::semantic) fn reject_unwritten_participant_role(
        &self,
        callee: &str,
        parameter: &str,
        argument: &Argument,
    ) -> Result<(), SemanticError> {
        if argument.role.is_some()
            || argument.role_resolution != ArgumentRoleResolution::Unspecified
            || !self.names_participant(&argument.expression)
        {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::invalid_argument_role(callee, parameter),
            span: argument_span(argument),
        })
    }
}

impl Analyzer {
    /// REQ-COPY-0028, REQ-COPY-0030: whether the argument of a verb is a value, which needs no
    /// role; then the role check ends.
    /// REQ-OWN-0089: otherwise a participant given to an `abs` parameter writes its role. An
    /// `erg` or `dat` participant is checked after its move (REQ-OWN-0078), so that the errors
    /// of the move keep their place.
    pub(in crate::semantic) fn is_value_argument_or_written(
        &self,
        callee: &str,
        parameter: &str,
        declared: &Role,
        argument: &Argument,
    ) -> Result<bool, SemanticError> {
        if self.value_fits(Some(declared), argument) {
            return Ok(true);
        }
        if *declared == Role::Abs {
            self.reject_unwritten_participant_role(callee, parameter, argument)?;
        }
        Ok(false)
    }
}

fn reads_value(role: Option<&Role>) -> bool {
    matches!(role, None | Some(Role::Abs | Role::Erg | Role::Dat))
}
