use crate::ast::{Argument, DispatchMode, Expr, Holding, Role, TypeName};
use crate::lexer::SourceSpan;

use super::VerbSignature;
use super::paths::paths_overlap;
use super::shapes::{argument_span, argument_type_matches, expression_span};
use crate::semantic::NodeYield;
use crate::semantic::analyzer::{Analyzer, canonical_type_name};
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::state::{AccessState, OwnershipState};

impl Analyzer {
    /// REQ-VIEW-0068: an `abs` binding cannot be lent as `ins`; it is read-only.
    pub(in crate::semantic) fn validate_explicit_owner_view(
        &self,
        callee: &str,
        argument: &Argument,
        parameter_index: usize,
        signature: &VerbSignature,
        role: &Role,
    ) -> Result<(), SemanticError> {
        if *role == Role::Abs
            && argument.role == Some(Role::Abs)
            && (self.is_readable_owner(&argument.expression)
                || self.is_readonly_scalar_expression(&argument.expression)
                || self.observes_fresh_value(&argument.expression, signature))
        {
            return Ok(());
        }
        self.validate_argument_role(
            callee,
            &signature.params[parameter_index].0,
            role,
            &argument.expression,
        )
    }

    pub(in crate::semantic) fn validate_argument_type(
        &self,
        callee: &str,
        parameter: &str,
        expected: &str,
        dispatch: DispatchMode,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if dispatch == DispatchMode::Dynamic {
            return self.validate_dynamic_argument(expected, expression);
        }
        self.validate_static_argument(callee, parameter, expected, expression)
    }

    /// REQ-TYPE-0013: a dynamic object of the role `expected` is passed on as
    /// it is; any other argument must be of a type that performs the role.
    fn validate_dynamic_argument(
        &self,
        expected: &str,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        if self.dynamic_role_for_expression(expression).is_some_and(|role| role == expected) {
            return Ok(());
        }
        let found = self.expression_type_name(expression).unwrap_or_else(|| "unknown".to_owned());
        let Some(type_name) = self.resolved_type_name(expression) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::DynamicRoleMismatch { role: expected.to_owned(), found },
                span: expression_span(expression),
            });
        };
        if self.performs_role(expected, &type_name) {
            return self.validate_dynamic_object(expected, type_name, expression_span(expression));
        }
        Err(SemanticError {
            kind: SemanticErrorKind::DynamicRoleMismatch { role: expected.to_owned(), found },
            span: expression_span(expression),
        })
    }

    fn validate_static_argument(
        &self,
        callee: &str,
        parameter: &str,
        expected: &str,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let found = self.expression_type_name(expression).unwrap_or_else(|| "unknown".to_owned());
        if argument_type_matches(expected, &found, expression) {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::TypeMismatch {
                callee: callee.to_owned(),
                parameter: parameter.to_owned(),
                expected: expected.to_owned(),
                found,
            },
            span: expression_span(expression),
        })
    }

    pub(in crate::semantic) fn bind_arguments(
        &self,
        callee: &str,
        signature: &VerbSignature,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Vec<usize>, SemanticError> {
        let named = arguments.iter().any(|argument| argument.name.is_some());
        let positional = arguments.iter().any(|argument| argument.name.is_none());
        if named && positional {
            return Err(SemanticError {
                kind: SemanticErrorKind::MixedArgumentModes { callee: callee.to_owned() },
                span,
            });
        }
        if arguments.len() != signature.params.len() {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        if !named {
            self.validate_positional_call(callee, signature, span)?;
            return Ok((0..arguments.len()).collect());
        }
        self.bind_named_arguments(callee, signature, arguments)
    }

    fn bind_named_arguments(
        &self,
        callee: &str,
        signature: &VerbSignature,
        arguments: &[Argument],
    ) -> Result<Vec<usize>, SemanticError> {
        let mut indices = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let name = argument.name.as_ref().expect("named call argument");
            let Some(index) = signature.params.iter().position(|parameter| parameter.0 == *name)
            else {
                return Err(SemanticError {
                    kind: SemanticErrorKind::UnknownParameter {
                        callee: callee.to_owned(),
                        name: name.clone(),
                    },
                    span: argument_span(argument),
                });
            };
            if indices.contains(&index) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::DuplicateArgument { name: name.clone() },
                    span: argument_span(argument),
                });
            }
            indices.push(index);
        }
        Ok(indices)
    }

    fn validate_positional_call(
        &self,
        callee: &str,
        signature: &VerbSignature,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        for left in 0..signature.params.len() {
            for right in (left + 1)..signature.params.len() {
                let (_, left_role, left_type) = &signature.params[left];
                let (_, right_role, right_type) = &signature.params[right];
                if left_role == right_role && left_type == right_type {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::AmbiguousPositionalCall {
                            callee: callee.to_owned(),
                        },
                        span,
                    });
                }
            }
        }
        Ok(())
    }

    pub(in crate::semantic) fn validate_argument_role(
        &self,
        callee: &str,
        parameter: &str,
        role: &Role,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let valid = match role {
            Role::Dat => true,
            Role::Erg => self.is_active_owner_argument(expression),
            Role::Abs => self.is_borrow_argument(expression),
            Role::Ins => self.is_exclusive_owner(expression),
        };
        if valid {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidArgumentRole {
                callee: callee.to_owned(),
                parameter: parameter.to_owned(),
            },
            span: expression_span(expression),
        })
    }

    /// REQ-OWN-0078: an argument to an `erg` or `dat` parameter that is a
    /// binding or a field path of a non-scalar value must be written with its
    /// role. The role is not inferred (REQ-OWN-0060), and the move that the
    /// call executes is named at the call, so an omitted role is rejected
    /// with `E1016`. A scalar is a value (ADR-0126) and a fresh owned value
    /// belongs to nobody else (ADR-0129); neither needs the role. The type
    /// is the argument's own, so a generic parameter is judged by what the
    /// call passes. The receiver of `x.verb()` is exempt for now: the form has
    /// no place for a role, and the analyzer builds it as an `Explicit`
    /// argument with no role, where a parsed omission is `Unspecified`. It runs
    /// after the move so that the errors of the move itself keep their place.
    pub(in crate::semantic) fn reject_unwritten_hand_over(
        &self,
        callee: &str,
        parameter: &str,
        argument: &Argument,
    ) -> Result<(), SemanticError> {
        if argument.role.is_some()
            || argument.role_resolution != crate::ast::ArgumentRoleResolution::Unspecified
            || !self.names_non_scalar_participant(&argument.expression)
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

    /// An owner is not handed over to a parameter whose type is written with `abs`, such as the
    /// `dat v: T` of `id[abs Page]`: the callee only observes what the parameter holds, so no
    /// participant would release the owner. An argument that observes is judged by its move, and a
    /// scalar is a value, which no participant observes (`E1147`).
    /// REQ-OWN-0128
    pub(super) fn reject_owner_for_observing_parameter(
        &self,
        callee: &str,
        (parameter, _, observed): &(String, Role, TypeName),
        argument: &Argument,
    ) -> Result<(), SemanticError> {
        if observed.reference_role != Some(Role::Abs) || self.type_name_is_scalar(&observed.name) {
            return Ok(());
        }
        let given = argument.expression.ungrouped();
        match self.recorded(given.id()) {
            Some(NodeYield::Value(held)) if held.holding == Holding::Owned => {
                let found = self.spelled(held, expression_span(given));
                Err(SemanticError {
                    kind: SemanticErrorKind::TypeMismatch {
                        callee: callee.to_owned(),
                        parameter: parameter.clone(),
                        expected: canonical_type_name(observed),
                        found: canonical_type_name(&found),
                    },
                    span: argument_span(argument),
                })
            }
            _ => Ok(()),
        }
    }

    /// Whether the expression is a binding, or a field path of one, whose type
    /// is not a scalar and which is not a fresh owned value.
    fn names_non_scalar_participant(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Grouping { expression, .. } => self.names_non_scalar_participant(expression),
            Expr::Identifier { .. } | Expr::FieldAccess { .. } => {
                self.root_binding_index(expression).is_some()
                    && !self.is_fresh_owned_value(expression)
                    && self
                        .expression_type_name(expression)
                        .is_some_and(|name| !self.type_name_is_scalar(&name))
            }
            _ => false,
        }
    }

    pub(in crate::semantic) fn is_owner_argument(&self, expression: &Expr) -> bool {
        let index = match expression {
            Expr::Identifier { name, span, .. } => self.binding(name, *span).ok(),
            Expr::FieldAccess { .. } => self.root_binding_index(expression),
            _ => None,
        };
        let Some(index) = index else { return false };
        let owner = matches!(self.model.bindings[index].role, Role::Erg | Role::Dat | Role::Ins)
            && matches!(self.model.bindings[index].ownership, OwnershipState::Active)
            && matches!(self.model.bindings[index].access, AccessState::Mutable);
        owner
            && (!matches!(expression, Expr::FieldAccess { .. })
                || self.expression_type(expression).is_some())
    }

    /// Whether the expression is not a plain binding and has a scalar type: a
    /// literal, an operator expression, a call result, a field or an element.
    /// Reading it copies a machine word, so there is nothing to move.
    pub(in crate::semantic) fn is_scalar_value_expression(&self, expression: &Expr) -> bool {
        !matches!(expression, Expr::Identifier { .. })
            && self
                .expression_type_name(expression)
                .is_some_and(|name| self.type_name_is_scalar(&name))
    }

    /// Whether the argument is an owner that an `erg` parameter can take over.
    /// REQ-OWN-0095: a field of an owner is one.
    fn is_active_owner_argument(&self, expression: &Expr) -> bool {
        // The result of a written copy is a new owned value (ADR-0126).
        if let Expr::Call { callee, arguments, .. } = expression
            && self.should_use_scalar_copy_intrinsic(callee, arguments)
        {
            return true;
        }
        // Any other expression of scalar type is a value (ADR-0126), and a
        // fresh owned value belongs to nobody else (ADR-0129), and neither does
        // a field of a value that nothing holds (ADR-0125), whose move is
        // checked where it is made; a binding keeps the checks of its ownership
        // state below.
        if self.is_scalar_value_expression(expression)
            || self.is_fresh_owned_value(expression)
            || Self::reads_temporary(expression)
        {
            return true;
        }
        // A view is not an owner, so an `erg` parameter cannot take it over.
        if matches!(expression, Expr::Borrow { .. }) {
            return false;
        }
        let Some(index) = self.root_binding_index(expression) else { return false };
        // A field that its owner still holds is an owner of its own, so the
        // move of another field does not matter; the move of this one is
        // checked where it is made.
        let held = match &self.model.bindings[index].ownership {
            OwnershipState::Active => true,
            OwnershipState::PartiallyMoved { .. } => matches!(expression, Expr::FieldAccess { .. }),
            OwnershipState::Moved | OwnershipState::Dropped => false,
        };
        matches!(self.model.bindings[index].role, Role::Erg | Role::Dat)
            && held
            && matches!(self.model.bindings[index].access, AccessState::Mutable)
    }

    pub(in crate::semantic) fn is_borrow_argument(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Identifier { name, span, .. } => {
                let Ok(index) = self.binding(name, *span) else { return false };
                self.model.bindings[index].role == Role::Abs
                    && !matches!(
                        self.model.bindings[index].ownership,
                        OwnershipState::PartiallyMoved { .. }
                            | OwnershipState::Moved
                            | OwnershipState::Dropped
                    )
            }
            Expr::Index { .. } => self.is_readable_owner(expression),
            Expr::Borrow { expression, .. } => self.is_readable_owner(expression),
            _ => false,
        }
    }

    pub(in crate::semantic) fn is_readable_owner(&self, expression: &Expr) -> bool {
        let Some(index) = self.root_binding_index(expression) else { return false };
        matches!(self.model.bindings[index].role, Role::Erg | Role::Abs | Role::Dat | Role::Ins)
            && matches!(
                self.model.bindings[index].ownership,
                OwnershipState::Active | OwnershipState::PartiallyMoved { .. }
            )
            && !self.model.bindings[index].access.is_suspended()
    }

    pub(in crate::semantic) fn is_readonly_scalar_expression(&self, expression: &Expr) -> bool {
        if !self.expression_type_name(expression).is_some_and(|name| self.names_value_type(&name)) {
            return false;
        }
        match expression {
            Expr::Integer { .. } | Expr::BoolLiteral { .. } => true,
            Expr::Binary { left, right, .. } => {
                self.is_readonly_scalar_expression(left)
                    && self.is_readonly_scalar_expression(right)
            }
            Expr::Cast { expression, .. } | Expr::Unary { expression, .. } => {
                self.is_readonly_scalar_expression(expression)
            }
            Expr::Grouping { expression, .. } => self.is_readonly_scalar_expression(expression),
            Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } => {
                self.is_readable_owner(expression)
            }
            _ => false,
        }
    }

    pub(in crate::semantic) fn is_exclusive_owner(&self, expression: &Expr) -> bool {
        let Some(index) = self.root_binding_index(expression) else { return false };
        matches!(self.model.bindings[index].role, Role::Erg | Role::Dat | Role::Ins)
            && self.can_be_lent(expression, index)
    }

    /// Whether the place `expression` of the binding `index` can be lent with `ins`: no view
    /// observes the binding, and it holds the place. A field that the binding still holds can be
    /// lent when another one has left (REQ-OWN-0096).
    /// REQ-VIEW-0054, REQ-VIEW-0047
    pub(in crate::semantic) fn can_be_lent(&self, expression: &Expr, index: usize) -> bool {
        self.holds_place(expression, index) && !self.model.bindings[index].access.is_frozen()
    }

    /// Whether the binding `index` holds the place `expression` of it: neither the binding nor a
    /// part of the place has left.
    pub(in crate::semantic) fn holds_place(&self, expression: &Expr, index: usize) -> bool {
        match &self.model.bindings[index].ownership {
            OwnershipState::Active => true,
            OwnershipState::PartiallyMoved { fields } => lent_path(expression)
                .is_some_and(|path| fields.iter().all(|moved| !paths_overlap(moved, &path))),
            OwnershipState::Moved | OwnershipState::Dropped => false,
        }
    }

    pub(in crate::semantic) fn root_binding_index(&self, expression: &Expr) -> Option<usize> {
        let (name, span) = match expression {
            Expr::Identifier { name, span, .. } => (name, span),
            Expr::FieldAccess { object, .. } => return self.root_binding_index(object),
            Expr::Index { target, .. } => return self.root_binding_index(target),
            Expr::Borrow { expression, .. } => return self.root_binding_index(expression),
            _ => return None,
        };
        self.binding(name, *span).ok()
    }
}

/// The path of fields that the place `expression` starts with, up to the first element: `node`
/// for `page.node`, `rows` for `page.rows[i].name`. `None` for a whole binding and for an element
/// of one.
fn lent_path(expression: &Expr) -> Option<String> {
    match expression {
        Expr::FieldAccess { object, field, .. } => match object.as_ref() {
            Expr::Identifier { .. } => Some(field.clone()),
            object if passes_through_element(object) => lent_path(object),
            object => lent_path(object).map(|path| format!("{path}.{field}")),
        },
        Expr::Index { target, .. } => lent_path(target),
        _ => None,
    }
}

fn passes_through_element(place: &Expr) -> bool {
    match place {
        Expr::Index { .. } => true,
        Expr::FieldAccess { object, .. } => passes_through_element(object),
        _ => false,
    }
}
