use crate::ast::{BinaryOp, Expr, HeldType, Role, StructFieldRole, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;
use crate::semantic::calls::shapes::literal_takes_type;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::literals::field_observes;
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    /// Judges the assignment of `value` to the field `field` of `object`. A compound assignment
    /// has an `operator`, which is judged after the place and the value.
    /// REQ-OWN-0021: a field assignment needs a mutable owner access path.
    /// REQ-CG-0083
    pub(crate) fn validate_field_assignment(
        &mut self,
        (object, field): (&Expr, &str),
        operator: Option<BinaryOp>,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let mark = self.next_borrow_id;
        let holder = self.validate_assignment_target(object, field, span)?;
        if self.pack_field(&holder.name, field).is_some() {
            let pack = (object, holder.name.as_str());
            return self.validate_pack_field_assignment(pack, field, operator, value, span);
        }
        self.ensure_struct_field_mutable(&holder, field, span)?;
        let structure = (object, &holder);
        let part =
            self.validate_struct_field_assignment(structure, field, operator, value, span)?;
        self.record_field_arena_provenance(object, field, value, span)?;
        self.replace_field_arena((object, field), value, span)?;
        self.record_place_views((object, Some(field)), &part, (value, mark))
    }

    /// Judges the object `object` of the assigned field `field` and gives its type.
    /// REQ-CG-0079: the object has its record before the value of the assignment is judged.
    fn validate_assignment_target(
        &mut self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<TypeName, SemanticError> {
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
        self.ensure_part_writable(object, (binding_index, name), object_span)?;
        if !matches!(object, Expr::Identifier { .. }) {
            self.reject_change_through_view(object, span)?;
            // A field that was moved out may be given a value again (ADR-0125): the path to it is
            // not read.
            if !self.assignment_restores_field(binding_index, object, field) {
                self.visit_expression(object)?;
            }
        }
        let Some(holder) = self.place_struct_type(object).or_else(|| self.place_pack_type(object))
        else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidFieldAssignmentTarget { field: field.to_owned() },
                span,
            });
        };
        self.record_read_path(object);
        Ok(holder)
    }

    /// Rejects an assignment to a field that observes. REQ-VIEW-0014, REQ-VIEW-0124
    pub(crate) fn ensure_struct_field_mutable(
        &self,
        holder: &TypeName,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.slot_role(holder, field) != Some(Role::Abs) {
            return Ok(());
        }
        let (struct_name, field) = (canonical_type_name(holder), field.to_owned());
        Err(SemanticError {
            kind: SemanticErrorKind::FrozenStructField { struct_name, field },
            span,
        })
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
    /// is judged when the assignment acts. REQ-OWN-0129: a field that is assigned owns what it takes.
    /// Gives the type of the field, with its role.
    fn validate_struct_field_assignment(
        &mut self,
        (object, holder): (&Expr, &TypeName),
        field: &str,
        operator: Option<BinaryOp>,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<TypeName, SemanticError> {
        let struct_name = canonical_type_name(holder);
        let Some(struct_field) = self.struct_field(&holder.name, field).cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name,
                    field: field.to_owned(),
                },
                span,
            });
        };
        let expected = self
            .place_type(object)
            .and_then(|type_name| self.specialized_field_type(&type_name, field))
            .unwrap_or_else(|| struct_field.ty.clone());
        self.visit_assigned_value(operator, Some(&expected), value)?;
        if let Some(operator) = operator {
            self.judge_assigned_operator(operator, HeldType::of(&expected).ok(), value, span)?;
        } else {
            let slot = (field, field_observes(&struct_field, &expected));
            self.validate_field_value_type(&struct_name, slot, &expected, value, span)?;
            self.validate_assigned_type((&struct_name, field), &expected, value, span)?;
        }
        // A struct, an enum or a resource moves out of its source exactly as
        // in a struct literal (ADR-0046 2.2, 3, ADR-0124); an `abs` field only
        // views it.
        if struct_field.role != StructFieldRole::Abs {
            self.reject_move_out_of_view(value, span)?;
        }
        let owning = struct_field.role != StructFieldRole::Abs
            && self.argument_moves_source(value, &expected);
        if matches!(struct_field.role, StructFieldRole::Erg | StructFieldRole::Value) {
            self.record_owned_value(value);
        }
        if owning {
            self.consume_owned_source(
                value,
                span,
                OwnershipCause::FieldAssignment { field: field.to_owned() },
            )?;
        }
        self.ensure_container_held(object)?;
        self.plan_try_unwind(value);
        if matches!(struct_field.role, StructFieldRole::Abs | StructFieldRole::Ins) {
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
        operator: Option<BinaryOp>,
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
        self.visit_assigned_value(operator, Some(&field_definition.ty), value)?;
        match operator {
            Some(operator) => self.judge_assigned_operator(
                operator,
                HeldType::of(&field_definition.ty).ok(),
                value,
                span,
            )?,
            None => self.validate_pack_value((pack, field), &field_definition.ty, value, span)?,
        }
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
