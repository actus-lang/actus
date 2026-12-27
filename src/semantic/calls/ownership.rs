use crate::ast::{Argument, Expr, Role, StructFieldRole, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::history::{OwnershipCause, Transition};
use super::super::state::OwnershipState;
use super::super::views::path_prefix;
use super::VerbSignature;
use super::shapes::argument_span;
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    /// Hands the argument `index` of `arguments`, the arguments of `callee` in
    /// the order of `signature`, over to its `dat` parameter: the role and the
    /// aliases are checked and the source is moved as at any other `dat`
    /// argument.
    /// REQ-OWN-0092, BUG-0280
    pub(in crate::semantic) fn hand_over_argument(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        index: usize,
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        let argument = &arguments[index];
        self.validate_call_argument(callee, argument, index, signature)?;
        let indices = (0..arguments.len()).collect::<Vec<_>>();
        self.validate_argument_aliases(arguments, &indices, signature)?;
        self.move_transferred_arguments(callee, std::slice::from_ref(argument), &[index], signature)
    }

    /// Moves every argument that a `dat` or `erg` parameter takes over.
    pub(super) fn move_transferred_arguments(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            let parameter_role = signature.params[*parameter_index].1.clone();
            match parameter_role {
                Role::Dat => {
                    let cause = OwnershipCause::DatArgument {
                        callee: callee.to_owned(),
                        parameter: signature.params[*parameter_index].0.clone(),
                    };
                    self.move_dat_argument(&argument.expression, argument_span(argument), cause)?;
                }
                // An `erg` parameter is a new owner inside the callee, which
                // cleans it up at its scope end (ADR-0016, ADR-0059). A struct,
                // an enum or an argument that holds a resource therefore
                // leaves the caller as for `dat` (ADR-0124); a scalar is read
                // and stays usable.
                Role::Erg
                    if self.argument_moves_source(
                        &argument.expression,
                        &signature.params[*parameter_index].2,
                    ) =>
                {
                    let cause = OwnershipCause::ErgArgument {
                        callee: callee.to_owned(),
                        parameter: signature.params[*parameter_index].0.clone(),
                    };
                    self.consume_owned_source(
                        &argument.expression,
                        argument_span(argument),
                        cause,
                    )?;
                }
                _ => {}
            }
            if matches!(parameter_role, Role::Dat | Role::Erg) {
                let parameter = &signature.params[*parameter_index];
                self.reject_unwritten_hand_over(callee, &parameter.0, argument)?;
                self.reject_owner_for_observing_parameter(callee, parameter, argument)?;
                self.record_owned_value(&argument.expression);
            } else if parameter_role == Role::Ins {
                self.record_lent_value(&argument.expression);
            }
        }
        Ok(())
    }

    /// REQ-VIEW-0067: an `abs` view cannot be passed to a `dat` parameter.
    pub(crate) fn move_dat_argument(
        &mut self,
        expression: &Expr,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        // A literal, an operator expression, a call result, a field or an
        // element of scalar type is a value with nothing to move (ADR-0126).
        // A field of a `zero_on_drop` owner is still rejected below, because
        // a copy would leave part of the secret where nothing zeroes it.
        if self.is_scalar_value_expression(expression) && !self.is_zero_on_drop_field(expression) {
            return Ok(());
        }
        // A fresh owned value belongs to nobody else, so it moves into the
        // callee with nothing to mark in the caller (ADR-0129).
        if self.is_fresh_owned_value(expression) {
            return Ok(());
        }
        // A field of an `ins` loan keeps its established message, which names
        // the loan (`E1082`); the view check adds the path for every other read.
        let through_loan = self
            .root_binding_index(expression)
            .is_some_and(|index| self.model.bindings[index].role == Role::Ins);
        if !through_loan {
            self.reject_move_out_of_view(expression, span)?;
        }
        if let Expr::FieldAccess { object, field, .. } = expression {
            if Self::reads_temporary(expression) {
                self.validate_struct_field_move(object, field, span)?;
                self.end_views_left_behind(expression);
                return Ok(());
            }
            return self.move_struct_field(object, field, span, cause);
        }
        if matches!(expression, Expr::Call { callee, .. } if matches!(callee.as_str(), "Ok" | "Err"))
        {
            return Ok(());
        }
        // The result of a written copy is a new owned value that no binding
        // holds, so there is nothing to move (ADR-0126).
        if let Expr::Call { callee, arguments, .. } = expression
            && self.should_use_scalar_copy_intrinsic(callee, arguments)
        {
            return Ok(());
        }
        let Expr::Identifier { name, span: identifier_span, .. } = expression else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidDatArgument {
                    name: self.describe_rejected_dat_argument(expression),
                },
                span,
            });
        };
        self.move_dat_binding(name, *identifier_span, span, cause)
    }

    /// REQ-COPY-0031: an `abs` or `ins` binding of a scalar type given to a `dat` parameter is a
    /// value; the callee gets a copy and the caller's binding is unchanged (BUG-0268).
    /// REQ-OWN-0119: so is a constant, which has no owner that could hand it over.
    fn move_dat_binding(
        &mut self,
        name: &str,
        identifier_span: SourceSpan,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        let Some(index) = self.participant(name, identifier_span)? else { return Ok(()) };
        self.reject_ins_dat_transfer(index, name, span)?;
        if self.model.bindings[index].role == Role::Abs && !self.binding_is_scalar(index) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidDatArgument { name: name.to_owned() },
                span,
            });
        }
        if self.model.bindings[index].access.is_frozen() {
            return Err(SemanticError {
                kind: SemanticErrorKind::MoveFrozen {
                    name: name.to_owned(),
                    borrow_ids: self.blocking_borrow_ids(index),
                },
                span,
            });
        }
        self.ensure_arena_references_inactive(index, name, span)?;
        // A scalar is copied into the callee and stays usable (ADR-0126).
        if self.binding_is_scalar(index) {
            return Ok(());
        }
        self.update_dat_ownership(index, span, cause)
    }

    /// REQ-OWN-0006, REQ-OWN-0025: a `dat` argument moves its source to exactly one destination.
    /// REQ-OWN-0052, REQ-OWN-0071: the source of a `dat` argument is `Moved` after the call.
    fn update_dat_ownership(
        &mut self,
        index: usize,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        match self.model.bindings[index].ownership.clone() {
            OwnershipState::Active => {
                self.record_ownership(index, OwnershipState::Moved, Transition::moved(cause, span));
                self.ownership_change_spans.insert(index, span);
            }
            OwnershipState::PartiallyMoved { .. }
            | OwnershipState::Moved
            | OwnershipState::Dropped => {
                return Err(SemanticError { kind: self.use_after_move(index), span });
            }
        }
        Ok(())
    }

    /// REQ-OWN-0022: moving a field marks its path as moved and leaves the other fields live.
    /// REQ-OWN-0009: a path that overlaps a moved one is rejected.
    pub(super) fn move_struct_field(
        &mut self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        let Some((name, object_span)) = root_binding(object) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidDatArgument { name: field.to_owned() },
                span,
            });
        };
        let index = self.binding(name, object_span)?;
        self.reject_ins_dat_transfer(index, name, span)?;
        self.validate_struct_field_move(object, field, span)?;
        self.ensure_holder_field_movable(object, field, span)?;
        let field_path = format_field_path(object, field);
        self.apply_struct_field_move(index, name, field_path, span, cause)
    }

    fn apply_struct_field_move(
        &mut self,
        index: usize,
        name: &str,
        field_path: String,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        if self.model.bindings[index].access.is_frozen() {
            return Err(SemanticError {
                kind: SemanticErrorKind::FieldBorrowConflict {
                    owner: name.to_owned(),
                    field: field_path,
                    borrow_ids: self.blocking_borrow_ids(index),
                },
                span,
            });
        }
        self.update_struct_field_ownership(index, name, field_path, span, cause)
    }

    fn update_struct_field_ownership(
        &mut self,
        index: usize,
        name: &str,
        field_path: String,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        match self.model.bindings[index].ownership.clone() {
            OwnershipState::Active => {
                self.record_ownership(
                    index,
                    OwnershipState::PartiallyMoved { fields: vec![field_path] },
                    Transition::moved(cause, span),
                );
                self.ownership_change_spans.insert(index, span);
                Ok(())
            }
            OwnershipState::PartiallyMoved { fields } => {
                self.append_struct_field_move(index, fields, field_path, span, cause)
            }
            OwnershipState::Moved => Err(SemanticError { kind: self.use_after_move(index), span }),
            OwnershipState::Dropped => Err(SemanticError {
                kind: SemanticErrorKind::UseAfterDrop { name: name.to_owned() },
                span,
            }),
        }
    }

    fn append_struct_field_move(
        &mut self,
        index: usize,
        fields: Vec<String>,
        field_path: String,
        span: SourceSpan,
        cause: OwnershipCause,
    ) -> Result<(), SemanticError> {
        if fields.iter().any(|moved| paths_overlap(moved, &field_path)) {
            return Err(SemanticError { kind: self.use_after_move(index), span });
        }
        // In one order, whatever the order of the moves: paths that moved the same fields agree.
        let mut updated = fields;
        updated.push(field_path);
        updated.sort_unstable();
        self.record_ownership(
            index,
            OwnershipState::PartiallyMoved { fields: updated },
            Transition::moved(cause, span),
        );
        self.ownership_change_spans.insert(index, span);
        Ok(())
    }

    fn is_zero_on_drop_field(&self, expression: &Expr) -> bool {
        let Expr::FieldAccess { object, .. } = expression else { return false };
        self.place_struct_type(object).is_some_and(|owner| {
            self.struct_types.get(&owner.name).is_some_and(|owner| owner.is_zero_on_drop())
        })
    }

    /// REQ-COPY-0023: a field of a `meta zero_on_drop` owner is not passed to a `dat` parameter
    /// (`E1145`).
    /// REQ-OWN-0084: a value field is part of its struct and leaves only with it (`E1010`).
    /// REQ-OWN-0135: a field whose slot only observes has no participant to hand over (`E1010`).
    fn validate_struct_field_move(
        &self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(owner) = self.place_struct_type(object) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidDatArgument { name: field.to_owned() },
                span,
            });
        };
        let owner_type = canonical_type_name(&owner);
        let Some(struct_field) = self.struct_field(&owner.name, field) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: owner_type,
                    field: field.to_owned(),
                },
                span,
            });
        };
        if self.struct_types.get(&owner.name).is_some_and(|definition| definition.is_zero_on_drop())
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::ZeroOnDropFieldMove {
                    owner: owner_type,
                    field: field.to_owned(),
                },
                span,
            });
        }
        let kind = match struct_field.role {
            StructFieldRole::Erg | StructFieldRole::Value
                if self.slot_role(&owner, field).is_some() =>
            {
                let given = self.specialized_field_type(&owner, field);
                let held = given.map(|given| TypeName { reference_role: None, ..given });
                let copyable = held.is_some_and(|held| self.type_is_copy(&held));
                let path = format!("{}.{field}", path_prefix(object));
                SemanticErrorKind::MoveOutOfView { path, loan: false, copyable }
            }
            StructFieldRole::Erg => return Ok(()),
            StructFieldRole::Value => {
                SemanticErrorKind::MoveOutOfValueField(crate::semantic::ValueFieldMove {
                    path: format!("{}.{field}", path_prefix(object)),
                    owner_type,
                    field: field.to_owned(),
                    field_type: struct_field.ty.to_string(),
                })
            }
            _ => SemanticErrorKind::InvalidDatArgument { name: field.to_owned() },
        };
        Err(SemanticError { kind, span })
    }

    /// REQ-OWN-0053, REQ-OWN-0054: an `ins` loan is never transferred as a `dat` value.
    /// REQ-COPY-0031: a scalar `ins` binding is a value, and a `dat` parameter gets its copy.
    fn reject_ins_dat_transfer(
        &self,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.model.bindings[index].role != Role::Ins || self.binding_is_scalar(index) {
            return Ok(());
        }
        Err(SemanticError { kind: SemanticErrorKind::EscapingLoan { name: name.to_owned() }, span })
    }
}

fn root_binding(expression: &Expr) -> Option<(&String, SourceSpan)> {
    match expression {
        Expr::Identifier { name, span, .. } => Some((name, *span)),
        Expr::FieldAccess { object, .. } => root_binding(object),
        _ => None,
    }
}

fn format_field_path(object: &Expr, field: &str) -> String {
    let prefix = format_expression_path(object);
    if prefix.is_empty() { field.to_owned() } else { format!("{prefix}.{field}") }
}

fn format_expression_path(expression: &Expr) -> String {
    match expression {
        Expr::Identifier { .. } => String::new(),
        Expr::FieldAccess { object, field, .. } => {
            let prefix = format_expression_path(object);
            if prefix.is_empty() { field.clone() } else { format!("{prefix}.{field}") }
        }
        _ => String::new(),
    }
}

fn paths_overlap(left: &str, right: &str) -> bool {
    left == right
        || left.strip_prefix(right).is_some_and(|suffix| suffix.starts_with('.'))
        || right.strip_prefix(left).is_some_and(|suffix| suffix.starts_with('.'))
}
