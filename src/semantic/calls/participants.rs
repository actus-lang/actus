//! Which arguments of a call write a role (ADR-0151). A participant is a value
//! whose state the action can change or observe: a binding of a type that is
//! not a scalar, or a field or element place of one. It writes its role at
//! every call, of a verb and of an intrinsic alike. A scalar is a value
//! (ADR-0126): reading it copies a machine word, so it needs no role for a
//! parameter that observes it, owns it or takes it over.

use crate::ast::{
    Argument, ArgumentRoleResolution, Expr, HeldType, Role, TypeName, names_scalar_type,
};

use super::shapes::argument_span;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-OWN-0089, REQ-OWN-0091: whether the expression names a participant:
    /// a binding, or a field or element place of one, whose type is not a
    /// scalar and which is not a fresh owned value. The argument's own type
    /// decides; a type parameter is not known to be a scalar, so a binding of
    /// type `T` is a participant. REQ-OWN-0138: a binding that the analysis made
    /// for a value of the statement names nobody.
    pub(in crate::semantic) fn names_participant(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Grouping { expression, .. } => self.names_participant(expression),
            Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } => {
                self.root_binding_index(expression).is_some()
                    && !self.is_fresh_owned_value(expression)
                    && !self.reads_step_of_fresh_value(expression)
                    && self.type_of(expression).is_some_and(|held| !self.is_scalar_type(held))
            }
            _ => false,
        }
    }

    /// Whether the type is a scalar of the language, or a type parameter that only a number can be
    /// given for.
    /// REQ-COPY-0032, REQ-TYPE-0081
    pub(in crate::semantic) fn is_scalar_type(&self, held: HeldType) -> bool {
        held.language_name().is_some_and(names_scalar_type) || self.is_numeric_parameter_type(held)
    }

    /// Whether no owner releases a value of the type: a scalar, or a `String`.
    /// REQ-OWN-0132, REQ-OWN-0135
    pub(in crate::semantic) fn is_released_by_nobody(&self, held: HeldType) -> bool {
        self.is_scalar_type(held) || held.is_language_type("String")
    }

    /// Whether a value of the type is read as a value where it is observed: a scalar, or a
    /// `String`, which a literal can be.
    pub(in crate::semantic) fn is_value_type(&self, type_name: &TypeName) -> bool {
        self.type_is_scalar(type_name) || type_name.name == "String"
    }

    /// Whether the expression has a scalar type: a scalar binding, a field or
    /// element of one, a literal, an operator expression or a call that
    /// returns a scalar.
    pub(in crate::semantic) fn has_scalar_type(&self, expression: &Expr) -> bool {
        self.type_of(expression).is_some_and(|held| self.is_scalar_type(held))
    }

    /// REQ-COPY-0028, REQ-COPY-0029: whether a scalar argument reads its value for the parameter: the
    /// parameter observes, owns or takes over the value (`abs`, `erg`, `dat`,
    /// or no role for an intrinsic's scalar parameter), and the call writes no
    /// role or one of those three. Each of them copies the value and leaves
    /// the caller's binding as it was (REQ-COPY-0018, REQ-COPY-0019). `ins`
    /// updates the caller's binding in place and stays explicit.
    pub(in crate::semantic) fn scalar_value_fits(
        &self,
        declared: Option<&Role>,
        argument: &Argument,
    ) -> bool {
        reads_value(declared)
            && reads_value(argument.role.as_ref())
            && self.has_scalar_type(&argument.expression)
    }

    /// REQ-COPY-0030: whether a string literal is given to a parameter that observes a
    /// `String`: the literal is a value nobody owns, so the call writes no
    /// role or `abs`.
    pub(in crate::semantic) fn observed_string_literal_fits(
        declared: Option<&Role>,
        argument: &Argument,
    ) -> bool {
        declared == Some(&Role::Abs)
            && matches!(argument.role, None | Some(Role::Abs))
            && matches!(strip_grouping(&argument.expression), Expr::StringLiteral { .. })
    }

    /// REQ-OWN-0089, REQ-OWN-0090: rejects a participant given without a
    /// written role with `E1016`, at the call of a verb, a role method and an
    /// intrinsic alike. An inferred role (ADR-0060) counts as written; only a
    /// scalar binding is inferred (REQ-VIEW-0083).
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
            kind: SemanticErrorKind::InvalidArgumentRole {
                callee: callee.to_owned(),
                parameter: parameter.to_owned(),
            },
            span: argument_span(argument),
        })
    }
}

impl Analyzer {
    /// REQ-COPY-0028, REQ-COPY-0030: whether the argument of a verb is a value that needs no
    /// role, a scalar or a string literal for an `abs` `String`; then the role check ends.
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
        if self.scalar_value_fits(Some(declared), argument)
            || Self::observed_string_literal_fits(Some(declared), argument)
        {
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

fn strip_grouping(expression: &Expr) -> &Expr {
    match expression {
        Expr::Grouping { expression, .. } => strip_grouping(expression),
        _ => expression,
    }
}
