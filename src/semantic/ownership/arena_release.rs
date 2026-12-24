use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Argument, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::{Analyzer, Ended};
use crate::semantic::calls::VerbSignature;
use crate::semantic::calls::shapes::{argument_span, expression_span};
use crate::semantic::errors::{ArenaHolderError, SemanticError, SemanticErrorKind};
use crate::semantic::views::{Origin, OriginRoot};

/// The arenas that ended before their owner did, each with the name of the owner.
pub(crate) type EndedArenas = BTreeMap<usize, String>;

impl Analyzer {
    /// Rejects moving, dropping, or overwriting an arena while a view derived
    /// from it (an `abs` or `ins` binding) is still live (ADR-0030).
    ///
    /// A view is live while its block is open, so it ends with its block as for
    /// E1011. Placed `erg` values do not block the release; they are rejected
    /// when they are read afterwards (`ensure_arena_alive`). Bindings that are
    /// not arena owners are ignored. A view is the binding that observes a placed value, and
    /// the value of any binding that holds such a view.
    /// REQ-VIEW-0041, REQ-VIEW-0042: an arena or a holder cannot be moved or dropped while a view
    /// of its values is live.
    /// REQ-VIEW-0075, REQ-VIEW-0082: an arena cannot be moved or dropped while a derived view is live.
    pub(in crate::semantic) fn ensure_arena_references_inactive(
        &mut self,
        arena_index: usize,
        arena_name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(arena_id) = self.binding_arena_provenance.get(&arena_index).copied() else {
            return Ok(());
        };
        if !self.is_arena_owner(arena_index) {
            return Ok(());
        }
        let mut live = self.open_binding_indices().into_iter().collect::<Vec<_>>();
        live.retain(|index| *index != arena_index);
        live.sort_unstable();
        let live_view = live.into_iter().find(|index| self.views_placed_value(*index, arena_id));
        let Some(view_index) = live_view else {
            let indices = self.binding_arena_provenance.keys().copied();
            let placed = indices.filter(|index| self.is_placed_in(*index, arena_id)).collect();
            let ended = Ended::Arena { arena: arena_id, owner: arena_index, placed };
            self.end_carried(&ended, span);
            return Ok(());
        };
        Err(SemanticError {
            kind: SemanticErrorKind::ArenaReferenceLive {
                arena: arena_name.to_owned(),
                reference: self.model.bindings[view_index].name.clone(),
            },
            span,
        })
    }

    /// Whether the binding `index` is or holds a live view of a value placed in `arena`. A value
    /// placed there itself ends with it.
    fn views_placed_value(&self, index: usize, arena: usize) -> bool {
        let binding = &self.model.bindings[index];
        let placed = |index: &usize| self.binding_lies_in(*index, arena);
        let views = matches!(binding.role, Role::Abs | Role::Ins);
        if !binding.ownership.is_live() || (placed(&index) && !views) {
            return false;
        }
        let origins = [self.binding_origins.get(&index), self.binding_held_views.get(&index)];
        (placed(&index) && views)
            || origins.into_iter().flatten().any(|origin| {
                origin
                    .bindings()
                    .iter()
                    .any(|source| placed(source) && !self.is_arena_owner(*source))
            })
    }

    /// Rejects ending the arenas that the binding `index` owns, or giving them to a verb that may
    /// end them, while the owner of a value placed in one still has something to release: the
    /// release would read the value.
    /// REQ-OWN-0100
    pub(in crate::semantic) fn ensure_placed_owners_ended(
        &self,
        index: usize,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(arena) = self.binding_arena_provenance.get(&index) else { return Ok(()) };
        let owns = self.is_arena_owner(index) && self.model.bindings[index].ownership.is_live();
        let placed = self
            .open_binding_indices()
            .into_iter()
            .filter(|index| self.binding_lies_in(*index, *arena))
            .filter(|index| !self.is_arena_owner(*index) && self.still_releases(*index))
            .min();
        match placed.filter(|_| owns) {
            Some(placed) => Err(self.arena_in_use(index, placed, span)),
            None => Ok(()),
        }
    }

    /// Whether the binding `index` is an owner with something to release. A part that has left is
    /// released by its new owner.
    /// REQ-OWN-0100
    fn still_releases(&self, index: usize) -> bool {
        matches!(self.model.bindings[index].role, Role::Erg | Role::Dat)
            && self.binding_still_holds(index, &|ty| self.type_owns_released_resource(ty))
    }

    fn arena_in_use(&self, arena: usize, reference: usize, span: SourceSpan) -> SemanticError {
        let name = |index: usize| self.model.bindings[index].name.clone();
        SemanticError {
            kind: SemanticErrorKind::ArenaReferenceLive {
                arena: name(arena),
                reference: name(reference),
            },
            span,
        }
    }

    /// Checks the arenas that the call `callee` takes over (`dat` and `erg`), which it may end:
    /// no value placed in one of them still has something to release (REQ-OWN-0100), and the
    /// call is given no such value, nor a view of one, beside the arena.
    /// REQ-OWN-0101
    pub(in crate::semantic) fn validate_given_arenas(
        &self,
        arguments: &[Argument],
        indices: &[usize],
        signature: &VerbSignature,
    ) -> Result<(), SemanticError> {
        for (position, (argument, index)) in arguments.iter().zip(indices).enumerate() {
            if !matches!(signature.params[*index].1, Role::Dat | Role::Erg) {
                continue;
            }
            let Some(owner) = self.given_arena_owner(&argument.expression) else { continue };
            self.ensure_placed_owners_ended(owner, argument_span(argument))?;
            let others = arguments.iter().enumerate().filter(|(other, _)| *other != position);
            for (_, other) in others {
                if let Some(placed) = self.reaches_placed_value(&other.expression, owner) {
                    return Err(self.arena_in_use(owner, placed, argument_span(other)));
                }
            }
        }
        Ok(())
    }

    /// As `ensure_placed_owners_ended`, for the arena that `value` gives away.
    /// REQ-OWN-0100
    pub(in crate::semantic) fn ensure_given_arena_free(
        &self,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match self.given_arena_owner(value) {
            Some(owner) => self.ensure_placed_owners_ended(owner, span),
            None => Ok(()),
        }
    }

    /// The owner that `value` takes an arena from: a binding or a field path of one, alone or as
    /// a part of a literal or a payload.
    fn given_arena_owner(&self, value: &Expr) -> Option<usize> {
        match value {
            Expr::Grouping { expression, .. } => self.given_arena_owner(expression),
            Expr::StructLit { fields, .. } => {
                fields.iter().find_map(|field| self.given_arena_owner(&field.value))
            }
            Expr::Constructor { arguments, .. } => {
                arguments.iter().find_map(|argument| self.given_arena_owner(&argument.expression))
            }
            Expr::Identifier { .. } | Expr::FieldAccess { .. } => {
                let holds = |ty: &TypeName| self.type_holds_arena(ty);
                self.resolved_type_name(value).filter(holds)?;
                self.root_binding_index(value).filter(|index| self.is_arena_owner(*index))
            }
            _ => None,
        }
    }

    /// A binding whose value lies in the arena that `owner` owns, and which `value` is, holds or
    /// observes.
    fn reaches_placed_value(&self, value: &Expr, owner: usize) -> Option<usize> {
        let arena = *self.binding_arena_provenance.get(&owner)?;
        let mut reached = self.viewed_by(value).bindings();
        reached.extend(self.views_in(value).bindings());
        reached.extend(value.place_root().and_then(|_| self.root_binding_index(value)));
        reached.into_iter().find(|index| self.is_placed_in(*index, arena))
    }

    /// Whether the value of the binding `index` lies in or holds `arena`, on some path.
    fn binding_lies_in(&self, index: usize, arena: usize) -> bool {
        let place = self.binding_arena_provenance.get(&index);
        place.is_some_and(|place| self.lies_in_arena(*place, arena))
    }

    /// Whether the value of the binding `index`, which owns no arena, lies in `arena`, on some path.
    pub(in crate::semantic) fn is_placed_in(&self, index: usize, arena: usize) -> bool {
        self.binding_lies_in(index, arena) && !self.is_arena_owner(index)
    }

    /// The owner `index`, which held the arena `replaced`, was given an arena: the values
    /// placed in the old one ended with it, unless it moved to another owner that lives, or is the
    /// one that comes back.
    /// REQ-CLEAN-0068, REQ-CLEAN-0099
    pub(in crate::semantic) fn replace_arena(&mut self, index: usize, replaced: Option<usize>) {
        let given = self.binding_arena_provenance.get(&index).copied();
        let ends = |arena: &usize| given != Some(*arena) && !self.arena_lives_on(*arena);
        if let Some(arena) = replaced.filter(ends) {
            self.ended_arenas.insert(arena, self.model.bindings[index].name.clone());
        }
        self.record_arena_binding(index);
    }

    /// Whether a live owner in scope has the arena.
    fn arena_lives_on(&self, arena: usize) -> bool {
        self.open_binding_indices().into_iter().any(|index| {
            self.binding_arena_provenance.get(&index) == Some(&arena)
                && self.is_arena_owner(index)
                && self.model.bindings[index].ownership.is_live()
        })
    }

    /// Rejects replacing the arena of a participant that the caller lent with `ins`: the loan
    /// gives the arena back whole, with the values that its owner placed in it.
    /// REQ-VIEW-0117
    pub(in crate::semantic) fn reject_replaced_loan(
        &self,
        index: usize,
        place_type: &TypeName,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !self.is_ins_parameter(index) || !self.type_holds_arena(place_type) {
            return Ok(());
        }
        let arena = self.model.bindings[index].name.clone();
        let kind = SemanticErrorKind::ArenaHolder(ArenaHolderError::LentArena { arena });
        Err(SemanticError { kind, span })
    }

    /// Rejects a call that lends a value which holds an arena to a generic verb, for a
    /// participant of a type parameter that the verb can replace with another value of it.
    /// REQ-VIEW-0117
    pub(in crate::semantic) fn reject_generic_arena_loan(
        &self,
        callee: &str,
        declared: &VerbSignature,
        arguments: &[Argument],
    ) -> Result<(), SemanticError> {
        let generic = declared.generic_participants(arguments);
        for (role, lent) in &generic {
            let holds = || {
                let ty = self.resolved_type_name(&lent.expression);
                ty.is_some_and(|ty| self.type_holds_arena(&ty))
            };
            let replaceable = generic
                .iter()
                .any(|(role, other)| **role != Role::Abs && !std::ptr::eq(*other, *lent));
            if **role == Role::Ins && replaceable && holds() {
                let kind = SemanticErrorKind::ArenaHolder(ArenaHolderError::GenericLoan {
                    argument: crate::semantic::views::path_prefix(&lent.expression),
                    callee: callee.to_owned(),
                });
                return Err(SemanticError { kind, span: argument_span(lent) });
            }
        }
        Ok(())
    }

    /// Rejects an action that takes or observes `value` when an arena that a participant of it
    /// lies in ended while the parts after `value` were evaluated. A scalar was read when it was
    /// written.
    /// REQ-VIEW-0119
    pub(in crate::semantic) fn ensure_participants_alive(
        &self,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        if self.is_scalar_value(value) {
            return Ok(());
        }
        let participants = self.participants_of(value);
        self.ensure_observed_arenas_alive(&participants, expression_span(value))
    }

    /// The participants that an action reaches through `value`: what a view of it observes, and the
    /// owner that the place starts from. A part that is itself a view is found through its owner.
    fn participants_of(&self, value: &Expr) -> Origin {
        let owner =
            self.root_binding_index(value).map(|index| Origin::of(OriginRoot::Binding(index)));
        owner.into_iter().fold(self.views_through(value), Origin::with)
    }

    /// What the part `value` of a literal or a payload reaches while the parts after it are
    /// evaluated. The field or the payload `observes` the value, or takes it with its views.
    /// REQ-VIEW-0119
    pub(in crate::semantic) fn held_by_part(&self, value: &Expr, observes: bool) -> Origin {
        if observes { self.participants_of(value) } else { self.views_in(value) }
    }

    /// [`Analyzer::ensure_arena_alive`] for every participant of `origin`.
    pub(super) fn ensure_observed_arenas_alive(
        &self,
        origin: &Origin,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        origin.bindings().into_iter().try_for_each(|index| {
            self.ensure_arena_alive(index, &self.model.bindings[index].name, span)
        })
    }

    /// Rejects the part at `span` of a literal or a payload when it ended an arena that `earlier`,
    /// what the parts before it observe, lies in: the value under construction holds these views.
    /// REQ-VIEW-0119
    pub(in crate::semantic) fn ensure_held_views_alive(
        &self,
        earlier: &Origin,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        for index in earlier.bindings() {
            let ended = self.arena_around(index).and_then(|arena| self.released_arena(arena));
            if let Some(arena) = ended {
                let reference = self.model.bindings[index].name.clone();
                let kind = SemanticErrorKind::ArenaReferenceLive { arena, reference };
                return Err(SemanticError { kind, span });
            }
        }
        Ok(())
    }

    /// Rejects a use of a value placed in an arena once no live owner of that
    /// arena is left in scope, because the arena was moved away or dropped.
    /// REQ-OWN-0044, REQ-OWN-0047: a value placed in an arena cannot be read once no live owner of
    /// the arena is left.
    pub(in crate::semantic) fn ensure_arena_alive(
        &self,
        index: usize,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(arena) = self.arena_around(index) else { return Ok(()) };
        self.note_turn_read(index, span);
        let Some(arena) = self.released_arena(arena) else { return Ok(()) };
        let reference = name.to_owned();
        Err(SemanticError {
            kind: SemanticErrorKind::ArenaReferenceReleased { arena, reference },
            span,
        })
    }

    /// The arena that the value of the binding `index` is placed in; none for an owner of arenas.
    fn arena_around(&self, index: usize) -> Option<usize> {
        let arena = self.binding_arena_provenance.get(&index).copied()?;
        (!self.is_arena_owner(index)).then_some(arena)
    }

    /// The name of the owner that `arena` ended with, also when that is one of several owners
    /// that may have it (`ArenaParts`).
    /// REQ-CLEAN-0068, REQ-CLEAN-0099
    pub(super) fn released_arena(&self, arena: usize) -> Option<String> {
        if let Some(owner) = self.ended_arenas.get(&arena) {
            return Some(owner.clone());
        }
        let Some(parts) = self.arena_parts.get(&arena) else {
            return self.arena_without_owner(arena);
        };
        parts.iter().find_map(|(part, owner)| {
            let carried = *part != arena && self.arena_parts.contains_key(part);
            let released = (*part != arena).then(|| self.released_arena(*part)).flatten();
            let owned = carried || self.arena_lives_on(*part);
            released.or_else(|| owner.clone().filter(|_| !owned))
        })
    }

    /// The first of the owners that `arena` had, when none of them is live in scope any more.
    fn arena_without_owner(&self, arena: usize) -> Option<String> {
        let owners: Vec<usize> = self
            .binding_arena_provenance
            .iter()
            .filter(|(owner, provenance)| **provenance == arena && self.is_arena_owner(**owner))
            .map(|(owner, _)| *owner)
            .collect();
        let open_bindings = self.open_binding_indices();
        let released = !owners.is_empty()
            && !owners.iter().any(|owner| {
                open_bindings.contains(owner) && self.model.bindings[*owner].ownership.is_live()
            });
        let owner = owners.iter().min().filter(|_| released)?;
        Some(self.model.bindings[*owner].name.clone())
    }

    /// Whether `index` is an `erg` or `dat` arena parameter, which the callee
    /// owns and may hand on (REQ-OWN-0002), as opposed to an `ins` loan of the
    /// caller's arena. A parameter assigned an arena that this verb created no
    /// longer names the caller's storage (REQ-OWN-0001).
    pub(in crate::semantic) fn is_arena_owner_parameter(&self, index: usize) -> bool {
        self.parameter_bindings.contains(&index)
            && self.is_arena_owner(index)
            && !self.reassigned_arena_parameters.contains(&index)
    }

    /// Whether `index` is an `ins` parameter, which outlives the verb call.
    pub(in crate::semantic) fn is_ins_parameter(&self, index: usize) -> bool {
        self.parameter_bindings.contains(&index) && self.model.bindings[index].role == Role::Ins
    }

    /// Whether `index` is an `erg` or `dat` binding of an arena or of a holder
    /// of one (ADR-0130): the binding that releases the arena.
    pub(in crate::semantic) fn is_arena_owner(&self, index: usize) -> bool {
        matches!(self.model.bindings[index].role, Role::Erg | Role::Dat)
            && self.binding_holds_arena(index)
    }

    pub(in crate::semantic) fn open_binding_indices(&self) -> BTreeSet<usize> {
        self.scopes.iter().flat_map(|scope| scope.bindings.values().copied()).collect()
    }
}
