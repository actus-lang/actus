//! Structs that own an arena (ADR-0130): which types and bindings are
//! holders, the role of an arena field (E1148), and the rule that a holder
//! cannot hold a value placed in its own arena (E1149).

use std::collections::BTreeSet;

use crate::ast::{
    Argument, Expr, Role, StructDef, StructField, StructFieldInit, StructFieldRole, TypeName,
};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{ArenaHolderError, SemanticError, SemanticErrorKind};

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

/// What a literal of a struct that holds an arena was given so far.
pub(super) struct HolderFields {
    /// The arenas that it takes.
    own: BTreeSet<usize>,
    /// The fields that it stores beside them.
    stored: Vec<StoredField>,
}

struct StoredField {
    field: String,
    span: SourceSpan,
    /// The arenas that the views in the value reach into.
    arenas: BTreeSet<usize>,
}

fn self_reference(holder: &str, field: &str, span: SourceSpan) -> SemanticError {
    let (holder, field) = (holder.to_owned(), field.to_owned());
    let error = ArenaHolderError::SelfReference { holder, field };
    SemanticError { kind: SemanticErrorKind::ArenaHolder(error), span }
}

impl Analyzer {
    /// Whether a struct owns an arena: a field that is no view holds one.
    /// REQ-OWN-0042: a struct that holds an arena is the arena's owner.
    pub(in crate::semantic) fn struct_holds_arena(&self, struct_name: &str) -> bool {
        self.struct_types.get(struct_name).is_some_and(|definition| {
            definition.fields.iter().any(|field| {
                !matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins)
                    && self.type_holds_arena(&field.ty)
            })
        })
    }

    /// Whether a value of `type_name` is an arena or owns one, at any depth: in a field, a
    /// payload, an element or a box.
    /// REQ-OWN-0042
    pub(in crate::semantic) fn type_holds_arena(&self, type_name: &TypeName) -> bool {
        self.some_part(type_name, &mut BTreeSet::new(), &|part| {
            part.reference_role.is_none() && part.is_language_type("Arena")
        })
    }

    /// The arenas that the payload `arguments` of the constructor `variant` bring into its value:
    /// those of a holder, so the new owner holds it (ADR-0130 3). A placed value is copied into
    /// the payload (REQ-OWN-0103). A bare arena in a payload keeps its established rule: a placed
    /// value is not readable once the arena moved into it. What a payload that is a view observes
    /// is told by its origin.
    pub(in crate::semantic) fn payload_arena_provenances(
        &self,
        enum_type: &TypeName,
        variant: &str,
        arguments: &[Argument],
    ) -> BTreeSet<usize> {
        let is_arena = |value: &Expr| {
            self.resolved_type_name(value).is_some_and(|ty| ty.is_language_type("Arena"))
        };
        let values = arguments.iter().enumerate().filter(|(position, argument)| {
            !is_arena(&argument.expression)
                && !self.payload_is_view(enum_type, variant, (*position, arguments))
        });
        values.flat_map(|(_, argument)| self.held_arena_provenances(&argument.expression)).collect()
    }

    /// Whether a binding is an arena or a holder of one, which carries the
    /// provenance of its arena (ADR-0030, ADR-0130).
    pub(in crate::semantic) fn binding_holds_arena(&self, index: usize) -> bool {
        self.binding_type_names
            .get(&index)
            .is_some_and(|type_name| self.type_holds_arena(type_name))
    }

    /// The type of the field `object.field` when it is an arena or a holder.
    pub(in crate::semantic) fn arena_field_type(
        &self,
        object: &Expr,
        field: &str,
    ) -> Option<&TypeName> {
        let struct_name = self.place_struct_type(object)?;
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

    /// The arenas that the values lie in that a place of a holder observes once it is given
    /// `value`: those that the views in `value` observe, and for a place that `observes`, `value`
    /// itself.
    /// REQ-OWN-0048
    fn arenas_observed(&self, value: &Expr, observes: bool) -> BTreeSet<usize> {
        let observed = self.held_by_part(value, observes).bindings().into_iter();
        let placed = observed.filter(|index| !self.is_arena_owner(*index));
        placed.filter_map(|index| self.binding_arena_provenance.get(&index).copied()).collect()
    }

    /// The arenas that a literal of the struct `struct_name` takes from places, read before any of
    /// them is taken. A place beside them that names a value of one of these arenas is `E1149`, and
    /// of another arena `E1078`. `None` for a struct that holds no arena.
    /// REQ-OWN-0048, REQ-OWN-0124. REQ-DIAG-0006: `E1149` at the field initializer.
    pub(super) fn holder_fields(
        &self,
        struct_name: &str,
        fields: &[StructFieldInit],
    ) -> Result<Option<HolderFields>, SemanticError> {
        if !self.struct_holds_arena(struct_name) {
            return Ok(None);
        }
        let places = fields.iter().filter(|field| self.is_named_place(&field.value));
        let (held, stored): (Vec<_>, Vec<_>) =
            places.partition(|field| self.field_holds_arena(struct_name, &field.name));
        let own = held.iter().flat_map(|field| self.arena_provenances(&field.value));
        let own = own.collect::<BTreeSet<_>>();
        for field in stored {
            let arenas = self.arena_provenances(&field.value);
            if !arenas.is_disjoint(&own) {
                return Err(self_reference(struct_name, &field.name, field.span));
            }
            if !arenas.is_empty() {
                let kind = SemanticErrorKind::CrossArenaReference { name: field.name.clone() };
                return Err(SemanticError { kind, span: field.span });
            }
        }
        Ok(Some(HolderFields { own, stored: Vec::new() }))
    }

    /// Judges the initializer `field` of a holder literal after its analysis: no view that the
    /// literal stores observes a value in an arena that the literal takes, before it or after it.
    /// REQ-OWN-0048, REQ-OWN-0124. REQ-DIAG-0006: `E1149` at the field initializer.
    pub(super) fn judge_holder_field(
        &self,
        struct_name: &str,
        field: &StructFieldInit,
        observes: bool,
        holder: &mut HolderFields,
    ) -> Result<(), SemanticError> {
        if !self.field_holds_arena(struct_name, &field.name) {
            let arenas = self.arenas_observed(&field.value, observes);
            holder.stored.push(StoredField { field: field.name.clone(), span: field.span, arenas });
        } else if !self.is_named_place(&field.value) {
            holder.own.extend(self.arena_provenances(&field.value));
        }
        match holder.stored.iter().find(|stored| !stored.arenas.is_disjoint(&holder.own)) {
            Some(stored) => Err(self_reference(struct_name, &stored.field, stored.span)),
            None => Ok(()),
        }
    }

    fn field_holds_arena(&self, struct_name: &str, field: &str) -> bool {
        self.struct_field(struct_name, field).is_some_and(|field| self.type_holds_arena(&field.ty))
    }

    /// Whether `value` names a place of a binding whose type is known before its analysis.
    fn is_named_place(&self, value: &Expr) -> bool {
        let place = match value.ungrouped() {
            Expr::Try { expression, .. } => expression.ungrouped(),
            place => place,
        };
        self.root_binding_index(place).is_some() && self.resolved_type_name(place).is_some()
    }

    /// Checks an assignment to a field of a holder. A field that holds an
    /// arena replaces the arena, which a live view forbids (E1079) and which
    /// cannot take a value of another arena; any other field cannot take a
    /// value of the holder's own arena (E1149).
    /// REQ-OWN-0048: a holder field cannot be assigned a value of the holder's own arena.
    /// REQ-DIAG-0006: `E1149` at the assignment.
    pub(in crate::semantic) fn validate_holder_field_assignment(
        &mut self,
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
        let name = self.model.bindings[index].name.clone();
        if self.arena_field_type(object, field).is_some() {
            let arenas = self.arena_provenances(value);
            self.ensure_arena_references_inactive(index, &name, span)?;
            self.ensure_placed_owners_ended(index, span)?;
            if arenas.iter().any(|arena| *arena != holder_arena) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::CrossArenaReference { name: field.to_owned() },
                    span,
                });
            }
            return Ok(());
        }
        let observes = self.view_field_role(object, field).is_some();
        self.reject_own_arena((index, holder_arena), field, (value, observes), span)
    }

    /// Rejects `value`, which the part `part` of the binding `index` is given, when it lies in
    /// `arena`, which the binding holds, or a view in it observes a value there.
    /// REQ-OWN-0048
    pub(in crate::semantic) fn reject_own_arena(
        &self,
        (index, arena): (usize, usize),
        part: &str,
        (value, observes): (&Expr, bool),
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !self.binding_still_holds(index, &|ty| self.type_holds_arena(ty)) {
            return Ok(());
        }
        let mut reached = self.arena_provenances(value);
        reached.extend(self.arenas_observed(value, observes));
        match reached.into_iter().any(|reached| self.lies_in_arena(reached, arena)) {
            true => Err(self_reference(&self.model.bindings[index].name, part, span)),
            false => Ok(()),
        }
    }

    /// Rejects moving the arena that a field holds out of its holder while a
    /// view of one of its values is live (E1079).
    /// REQ-VIEW-0041: the arena field of a holder cannot be moved out while a view of its values is
    /// live.
    pub(in crate::semantic) fn ensure_holder_field_movable(
        &mut self,
        object: &Expr,
        field: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.arena_field_type(object, field).is_none() {
            return Ok(());
        }
        let Some(index) = self.root_binding_index(object) else { return Ok(()) };
        let name = self.model.bindings[index].name.clone();
        self.ensure_arena_references_inactive(index, &name, span)
    }
}
