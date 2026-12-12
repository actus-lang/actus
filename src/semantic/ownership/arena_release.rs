use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Argument, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::VerbSignature;
use crate::semantic::calls::shapes::argument_span;
use crate::semantic::errors::{ArenaHolderError, SemanticError, SemanticErrorKind};

/// The arenas that ended before their owner did, each with the name of the owner.
pub(crate) type EndedArenas = BTreeMap<usize, String>;

/// The arenas that ended before a loop, and those that a path out of a turn of it leaves ended.
pub(crate) struct LoopArenas {
    before: EndedArenas,
    left: EndedArenas,
}

impl LoopArenas {
    pub(in crate::semantic) fn at(ended: &EndedArenas) -> Self {
        Self { before: ended.clone(), left: EndedArenas::new() }
    }

    /// Adds the arenas that a path out of the loop ended to `ended`, those of its last turn.
    pub(in crate::semantic) fn join(self, ended: &mut EndedArenas) {
        ended.extend(self.left);
    }
}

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
        &self,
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
        let Some(view_index) = live_view else { return Ok(()) };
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
        let placed = |index: &usize| self.binding_arena_provenance.get(index) == Some(&arena);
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
            .filter(|index| self.binding_arena_provenance.get(index) == Some(arena))
            .filter(|index| !self.is_arena_owner(*index) && self.still_releases(*index))
            .min();
        match placed.filter(|_| owns) {
            Some(placed) => Err(self.arena_in_use(index, placed, span)),
            None => Ok(()),
        }
    }

    /// Whether the binding `index` is an owner with something to release.
    fn still_releases(&self, index: usize) -> bool {
        let binding = &self.model.bindings[index];
        matches!(binding.role, Role::Erg | Role::Dat)
            && binding.ownership.is_live()
            && self
                .binding_type_names
                .get(&index)
                .is_some_and(|type_name| self.type_owns_released_resource(type_name))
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
        let arena = self.binding_arena_provenance.get(&owner)?;
        let mut reached = self.viewed_by(value).bindings();
        reached.extend(self.views_in(value).bindings());
        reached.extend(value.place_root().and_then(|_| self.root_binding_index(value)));
        reached.into_iter().find(|index| {
            self.binding_arena_provenance.get(index) == Some(arena) && !self.is_arena_owner(*index)
        })
    }

    /// The owner `index`, which held the arena `replaced`, was given another one: the values
    /// placed in the old one ended with it, unless it moved to another owner that lives.
    /// REQ-CLEAN-0068
    pub(in crate::semantic) fn replace_arena(&mut self, index: usize, replaced: Option<usize>) {
        if let Some(arena) = replaced.filter(|arena| !self.arena_lives_on(*arena)) {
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
                    argument: crate::semantic::ownership::path_prefix(&lent.expression),
                    callee: callee.to_owned(),
                });
                return Err(SemanticError { kind, span: argument_span(lent) });
            }
        }
        Ok(())
    }

    /// Keeps the arenas that have ended at a `break` or a `continue` of the innermost loop.
    pub(in crate::semantic) fn leave_turn_with_arenas(&mut self) {
        if let Some(arenas) = self.loop_arenas.last_mut() {
            arenas.left.extend(self.ended_arenas.clone());
        }
    }

    /// Rejects the next turn of a loop when a turn ended the arena of a value that was placed
    /// before the loop and that the body reads.
    /// REQ-CLEAN-0068
    pub(in crate::semantic) fn reject_values_of_ended_arenas(&self) -> Result<(), SemanticError> {
        let (Some(arenas), Some(entry), Some(names)) =
            (self.loop_arenas.last(), self.loop_entry_ownership.last(), self.loop_names.last())
        else {
            return Ok(());
        };
        let open = self.open_binding_indices();
        let read = |index: &usize| {
            let binding = &self.model.bindings[*index];
            let live = open.contains(index) && binding.ownership.is_live();
            live && names.reads_from_before(&binding.name)
        };
        let ended = (0..entry.len()).filter(read).find_map(|index| {
            let arena = self.binding_arena_provenance.get(&index)?;
            let name = self.ended_arenas.get(arena)?;
            (!arenas.before.contains_key(arena)).then_some((index, name))
        });
        match ended {
            Some((index, name)) => Err(SemanticError {
                kind: SemanticErrorKind::ArenaReferenceReleased {
                    arena: name.clone(),
                    reference: self.model.bindings[index].name.clone(),
                },
                span: names.span,
            }),
            None => Ok(()),
        }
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
        let Some(arena_id) = self.binding_arena_provenance.get(&index).copied() else {
            return Ok(());
        };
        if self.is_arena_owner(index) {
            return Ok(());
        }
        if let Some(arena) = self.ended_arenas.get(&arena_id) {
            return Err(SemanticError {
                kind: SemanticErrorKind::ArenaReferenceReleased {
                    arena: arena.clone(),
                    reference: name.to_owned(),
                },
                span,
            });
        }
        let owners: Vec<usize> = self
            .binding_arena_provenance
            .iter()
            .filter(|(owner, provenance)| **provenance == arena_id && self.is_arena_owner(**owner))
            .map(|(owner, _)| *owner)
            .collect();
        let open_bindings = self.open_binding_indices();
        let released = !owners.is_empty()
            && !owners.iter().any(|owner| {
                open_bindings.contains(owner) && self.model.bindings[*owner].ownership.is_live()
            });
        let Some(owner) = owners.iter().min().filter(|_| released) else { return Ok(()) };
        Err(SemanticError {
            kind: SemanticErrorKind::ArenaReferenceReleased {
                arena: self.model.bindings[*owner].name.clone(),
                reference: name.to_owned(),
            },
            span,
        })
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
    pub(super) fn is_arena_owner(&self, index: usize) -> bool {
        matches!(self.model.bindings[index].role, Role::Erg | Role::Dat)
            && self.binding_holds_arena(index)
    }

    fn open_binding_indices(&self) -> BTreeSet<usize> {
        self.scopes.iter().flat_map(|scope| scope.bindings.values().copied()).collect()
    }
}
