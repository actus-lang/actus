use crate::ast::{Expr, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;
use crate::semantic::calls::shapes::literal_takes_type;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-OWN-0021: a field assignment needs a mutable owner access path.
    pub(crate) fn validate_field_assignment(
        &mut self,
        object: &Expr,
        field: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let mark = self.next_borrow_id;
        let struct_name = self.validate_assignment_target(object, field, span)?;
        if self.pack_field(&struct_name, field).is_some() {
            return self.validate_pack_field_assignment((object, &struct_name), field, value, span);
        }
        self.ensure_struct_field_mutable(&struct_name, field, span)?;
        let part =
            self.validate_struct_field_assignment(object, &struct_name, field, value, span)?;
        self.record_field_arena_provenance(object, field, value, span)?;
        self.replace_field_arena((object, field), value, span)?;
        self.record_place_views((object, Some(field)), &part, (value, mark))
    }

    fn validate_assignment_target(
        &mut self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<String, SemanticError> {
        let Some((name, object_span)) = super::access::root_binding(object) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidFieldAssignmentTarget { field: field.to_owned() },
                span,
            });
        };
        self.reject_constant_assignment(name, object_span)?;
        let binding_index = self.binding(name, object_span)?;
        self.validate_assignment_owner(binding_index, name, field, span)?;
        self.reject_write_to_pending_place(object, field, span)?;
        // A field that was moved out may be given a value again (ADR-0125): the path to it is
        // not read.
        let restores = self.assignment_restores_field(binding_index, object, field);
        if !restores {
            self.ensure_mutable(binding_index, name, object_span)?;
        }
        if !matches!(object, Expr::Identifier { .. }) {
            self.validate_mutable_field_path(object, span)?;
            if !restores {
                self.visit_expression(object)?;
            }
        }
        let Some(struct_name) =
            self.place_struct_type(object).or_else(|| self.place_pack_type(object))
        else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidFieldAssignmentTarget { field: field.to_owned() },
                span,
            });
        };
        Ok(struct_name)
    }

    fn validate_mutable_field_path(
        &self,
        object: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Expr::FieldAccess { object: parent, field, .. } = object else {
            return Ok(());
        };
        self.validate_mutable_field_path(parent, span)?;
        let Some(parent_type) = self.place_struct_type(parent) else { return Ok(()) };
        self.ensure_struct_field_mutable(&parent_type, field, span)
    }

    pub(crate) fn ensure_struct_field_mutable(
        &self,
        struct_name: &str,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(definition) = self.struct_field(struct_name, field) else { return Ok(()) };
        super::roles::ensure_field_mutable(struct_name, definition, span)
    }

    /// REQ-OWN-0023: a frozen owner cannot be mutated through a field path.
    fn validate_assignment_owner(
        &self,
        binding_index: usize,
        name: &str,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !matches!(self.model.bindings[binding_index].role, Role::Erg | Role::Ins) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidFieldAssignmentTarget { field: field.to_owned() },
                span,
            });
        }
        if let crate::semantic::AccessState::Frozen { borrow_ids } =
            &self.model.bindings[binding_index].access
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::FieldBorrowConflict {
                    owner: name.to_owned(),
                    field: field.to_owned(),
                    borrow_ids: borrow_ids.clone(),
                },
                span,
            });
        }
        Ok(())
    }

    /// REQ-TYPE-0002: the value must have the declared field type. REQ-CLEAN-0017: the owned
    /// payload the field held is replaced by `replace_owned_field`. REQ-CLEAN-0088, BUG-0273: the exit
    /// list of a `?` is planned while the field still holds its old value. REQ-OWN-0123: the object
    /// is judged when the assignment acts. Gives the type of the field, with its role.
    fn validate_struct_field_assignment(
        &mut self,
        object: &Expr,
        struct_name: &str,
        field: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<TypeName, SemanticError> {
        let Some(struct_field) = self.struct_field(struct_name, field).cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: struct_name.to_owned(),
                    field: field.to_owned(),
                },
                span,
            });
        };
        let expected = self
            .resolved_type_name(object)
            .and_then(|type_name| self.specialized_field_type(&type_name, field))
            .unwrap_or_else(|| struct_field.ty.clone());
        self.visit_expression_with_expected(value, Some(&expected))?;
        self.validate_field_value_type(struct_name, &struct_field, &expected, value, span)?;
        self.validate_assigned_type((struct_name, field), &expected, value, span)?;
        // A struct, an enum or a resource moves out of its source exactly as
        // in a struct literal (ADR-0046 2.2, 3, ADR-0124); an `abs` field only
        // views it.
        if struct_field.role != crate::ast::StructFieldRole::Abs {
            self.reject_move_out_of_view(value, span)?;
        }
        let owning = struct_field.role != crate::ast::StructFieldRole::Abs
            && self.argument_moves_source(value, &expected);
        if owning {
            self.consume_owned_source(
                value,
                span,
                OwnershipCause::FieldAssignment { field: field.to_owned() },
            )?;
        }
        self.ensure_container_held(object)?;
        self.plan_try_unwind(value);
        if matches!(
            struct_field.role,
            crate::ast::StructFieldRole::Abs | crate::ast::StructFieldRole::Ins
        ) {
            return Ok(TypeName { reference_role: Some(Role::Abs), ..expected });
        }
        self.replace_owned_field(object, field, &expected, span);
        Ok(expected)
    }

    /// Whether the assigned `value` has the type `expected` of the field, or is a literal that
    /// takes it.
    /// REQ-TYPE-0081
    fn validate_assigned_type(
        &self,
        (struct_name, field): (&str, &str),
        expected: &TypeName,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if literal_takes_type(&expected.name, value) || self.value_has_type(expected, value) {
            return Ok(());
        }
        let (expected, found) = self.mismatched_type_names(expected, value);
        let (struct_name, field) = (struct_name.to_owned(), field.to_owned());
        let kind =
            SemanticErrorKind::StructFieldTypeMismatch { struct_name, field, expected, found };
        Err(SemanticError { kind, span })
    }

    fn validate_pack_field_assignment(
        &mut self,
        (object, pack): (&Expr, &str),
        field: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let field_definition =
            self.pack_field(pack, field).cloned().ok_or_else(|| SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: pack.to_owned(),
                    field: field.to_owned(),
                },
                span,
            })?;
        if !matches!(field_definition.role, Role::Erg) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidFieldAssignmentTarget { field: field.to_owned() },
                span,
            });
        }
        self.visit_expression_with_expected(value, Some(&field_definition.ty))?;
        self.validate_pack_value((pack, field), &field_definition.ty, value, span)?;
        self.ensure_container_held(object)?;
        self.plan_try_unwind(value);
        Ok(())
    }

    /// Records the arena that the field `object.field` holds after the assignment of `value`: an
    /// arena, or one that a holder brings. A placed value is copied into the field.
    /// REQ-OWN-0103
    fn record_field_arena_provenance(
        &mut self,
        object: &Expr,
        field: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some((name, object_span)) = super::access::root_binding(object) else { return Ok(()) };
        let binding_index = self.binding(name, object_span)?;
        self.validate_holder_field_assignment(object, field, value, span)?;
        self.reject_local_arena_in_parameter_place(object, &format!(".{field}"), value, span)?;
        // A placed value is copied into the field.
        let arenas = self.held_arena_provenances(value);
        if !arenas.is_empty() {
            self.validate_arena_provenance_target(binding_index, name, value, span)?;
        }
        self.field_arena_provenance.remove(&(binding_index, field.to_owned()));
        if arenas.len() > 1 {
            return Err(SemanticError {
                kind: SemanticErrorKind::CrossArenaReference { name: field.to_owned() },
                span,
            });
        }
        if let Some(arena_id) = arenas.into_iter().next() {
            self.field_arena_provenance.insert((binding_index, field.to_owned()), arena_id);
        }
        Ok(())
    }
}
