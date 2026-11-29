//! Structs that own an arena (ADR-0130): which types and bindings are
//! holders, the role of an arena field (E1148), and the rule that a holder
//! cannot hold a value placed in its own arena (E1149).

use crate::ast::{Expr, Role, StructDef, StructField, StructFieldInit, StructFieldRole, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{ArenaHolderError, SemanticError, SemanticErrorKind};

/// How many struct levels a holder may nest before the search gives up, so a
/// recursive declaration cannot loop.
const HOLDER_SEARCH_DEPTH: usize = 8;

/// Rejects a struct field of an arena type whose role is not `erg` (E1148).
/// An `ins` field keeps its own error, and a `meta copy` struct keeps E1146,
/// which is reported for the same field later.
/// REQ-TYPE-0011: an arena field is declared `erg`, otherwise `E1148`. REQ-COPY-0026: a `meta copy`
/// struct keeps `E1146`.
pub(super) fn validate_arena_field_role(
    definition: &StructDef,
    field: &StructField,
) -> Result<(), SemanticError> {
    let owned_elsewhere = definition.is_copy() || field.role == StructFieldRole::Ins;
    if owned_elsewhere || field.ty.name != "Arena" || field.role == StructFieldRole::Erg {
        return Ok(());
    }
    Err(SemanticError {
        kind: SemanticErrorKind::ArenaHolder(ArenaHolderError::FieldRole {
            struct_name: definition.name.clone(),
            field: field.name.clone(),
        }),
        span: field.span,
    })
}

impl Analyzer {
    /// Whether a struct owns an arena: an `erg` field of an arena type, or a
    /// field that owns a struct that does.
    /// REQ-OWN-0042: a struct that holds an arena is the arena's owner.
    pub(in crate::semantic) fn struct_holds_arena(&self, struct_name: &str) -> bool {
        self.struct_holds_arena_within(struct_name, 0)
    }

    fn struct_holds_arena_within(&self, struct_name: &str, depth: usize) -> bool {
        let Some(definition) = self.struct_types.get(struct_name) else { return false };
        depth <= HOLDER_SEARCH_DEPTH
            && definition.fields.iter().any(|field| {
                field.role != StructFieldRole::Abs
                    && field.role != StructFieldRole::Ins
                    && (field.ty.name == "Arena"
                        || self.struct_holds_arena_within(&field.ty.name, depth + 1))
            })
    }

    /// Whether a value of `type_name` is an arena or owns one: a holder, or an
    /// enum such as `Option[Holder]` whose payload type is a holder.
    pub(in crate::semantic) fn type_holds_arena(&self, type_name: &TypeName) -> bool {
        type_name.name == "Arena" || self.type_holds_holder(type_name, 0)
    }

    /// Whether `type_name` is a holder struct, or a generic type that has one
    /// as an owned argument. A bare arena is not a holder.
    fn type_holds_holder(&self, type_name: &TypeName, depth: usize) -> bool {
        if depth > HOLDER_SEARCH_DEPTH
            || matches!(type_name.reference_role, Some(Role::Abs | Role::Ins))
        {
            return false;
        }
        self.struct_holds_arena(&type_name.name)
            || type_name
                .arguments
                .iter()
                .any(|argument| self.type_holds_holder(argument, depth + 1))
    }

    /// The provenance of an enum or `Result` constructor call: the arena that
    /// the payload takes along when the payload is a holder, so the new owner
    /// holds it (ADR-0130 3). A bare arena in a payload keeps its established
    /// rule (a placed value is not readable once the arena moved into it).
    pub(in crate::semantic) fn payload_arena_provenances(
        &self,
        expression: &Expr,
    ) -> std::collections::HashSet<usize> {
        let arguments = match expression {
            Expr::Call { callee, arguments, .. }
                if matches!(callee.as_str(), "Some" | "Ok" | "Err") =>
            {
                arguments
            }
            Expr::MethodCall { receiver, arguments, .. }
                if self.enum_receiver_name(receiver).is_some() =>
            {
                arguments
            }
            _ => return std::collections::HashSet::new(),
        };
        arguments
            .iter()
            .filter(|argument| {
                self.resolved_type_name(&argument.expression)
                    .is_some_and(|type_name| self.type_holds_holder(&type_name, 0))
            })
            .flat_map(|argument| self.arena_provenances(&argument.expression))
            .collect()
    }

    /// Whether a binding is an arena or a holder of one, which carries the
    /// provenance of its arena (ADR-0030, ADR-0130).
    pub(in crate::semantic) fn binding_holds_arena(&self, index: usize) -> bool {
        self.binding_type_names
            .get(&index)
            .is_some_and(|type_name| self.type_holds_arena(type_name))
    }

    /// The type of the field `object.field` when it is an arena or a holder.
    fn arena_field_type(&self, object: &Expr, field: &str) -> Option<&TypeName> {
        let struct_name = self.expression_struct_type(object)?;
        let field = self.struct_field(&struct_name, field)?;
        self.type_holds_arena(&field.ty).then_some(&field.ty)
    }

    /// The provenance of the arena that the field `object.field` holds: the
    /// provenance of the holder it is read from (ADR-0130).
    /// REQ-OWN-0043: a value placed through a holder has the holder as its provenance root.
    pub(in crate::semantic) fn holder_field_provenance(
        &self,
        object: &Expr,
        field: &str,
    ) -> Option<usize> {
        self.arena_field_type(object, field)?;
        let index = self.root_binding_index(object)?;
        self.binding_arena_provenance.get(&index).copied()
    }

    /// Rejects `place` through the arena field of a view: an `abs` holder only
    /// reads, so placing is a mutation through a view (E1051).
    /// REQ-VIEW-0044: placing through an `abs` holder is a mutation through a view.
    pub(in crate::semantic) fn reject_place_through_view(
        &self,
        receiver: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Expr::FieldAccess { object, field, .. } = receiver else { return Ok(()) };
        let Some(index) = self.root_binding_index(object) else { return Ok(()) };
        if self.arena_field_type(object, field).is_none()
            || self.model.bindings[index].role != Role::Abs
        {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidMutation {
                name: self.model.bindings[index].name.clone(),
            },
            span,
        })
    }

    /// Rejects a holder literal whose fields hold a value of the arena that
    /// the literal itself takes, or a value of another arena (ADR-0130 5).
    /// REQ-OWN-0048: a holder field cannot hold a value of the holder's own arena. REQ-DIAG-0006:
    /// `E1149` at the field initializer.
    pub(in crate::semantic) fn reject_holder_literal_self_reference(
        &self,
        struct_name: &str,
        fields: &[StructFieldInit],
    ) -> Result<(), SemanticError> {
        if !self.struct_holds_arena(struct_name) {
            return Ok(());
        }
        let mut own_arenas = std::collections::HashSet::new();
        let mut stored = Vec::new();
        for initializer in fields {
            let holds_arena = self
                .struct_field(struct_name, &initializer.name)
                .is_some_and(|field| self.type_holds_arena(&field.ty));
            if holds_arena {
                own_arenas.extend(self.arena_provenances(&initializer.value));
            } else {
                stored.push(initializer);
            }
        }
        for initializer in stored {
            let arenas = self.arena_provenances(&initializer.value);
            if arenas.is_empty() {
                continue;
            }
            let kind = if arenas.iter().any(|arena| own_arenas.contains(arena)) {
                SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference {
                    holder: struct_name.to_owned(),
                    field: initializer.name.clone(),
                })
            } else {
                SemanticErrorKind::CrossArenaReference { name: initializer.name.clone() }
            };
            return Err(SemanticError { kind, span: initializer.span });
        }
        Ok(())
    }

    /// Checks an assignment to a field of a holder. A field that holds an
    /// arena replaces the arena, which a live view forbids (E1079) and which
    /// cannot take a value of another arena; any other field cannot take a
    /// value of the holder's own arena (E1149).
    /// REQ-OWN-0048: a holder field cannot be assigned a value of the holder's own arena.
    /// REQ-DIAG-0006: `E1149` at the assignment.
    pub(in crate::semantic) fn validate_holder_field_assignment(
        &self,
        object: &Expr,
        field: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(index) = self.root_binding_index(object) else { return Ok(()) };
        let Some(holder_arena) = self.binding_arena_provenance.get(&index).copied() else {
            return Ok(());
        };
        if !self.binding_holds_arena(index) {
            return Ok(());
        }
        let name = &self.model.bindings[index].name;
        let arenas = self.arena_provenances(value);
        if self.arena_field_type(object, field).is_some() {
            self.ensure_arena_references_inactive(index, name, span)?;
            if arenas.iter().any(|arena| *arena != holder_arena) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::CrossArenaReference { name: field.to_owned() },
                    span,
                });
            }
            return Ok(());
        }
        if !arenas.contains(&holder_arena) {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference {
                holder: name.clone(),
                field: field.to_owned(),
            }),
            span,
        })
    }

    /// Rejects moving the arena that a field holds out of its holder while a
    /// view of one of its values is live (E1079).
    /// REQ-VIEW-0041: the arena field of a holder cannot be moved out while a view of its values is
    /// live.
    pub(in crate::semantic) fn ensure_holder_field_movable(
        &self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.arena_field_type(object, field).is_none() {
            return Ok(());
        }
        let Some(index) = self.root_binding_index(object) else { return Ok(()) };
        self.ensure_arena_references_inactive(index, &self.model.bindings[index].name, span)
    }
}
