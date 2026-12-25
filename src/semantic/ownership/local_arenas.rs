//! Arenas that a verb creates stay in that verb (ADR-0030, REQ-OWN-0001).
//!
//! The storage of `Arena[N]()` is a slot of the frame of the verb that
//! evaluates it on both back ends, so an arena that leaves the verb refers into
//! a released frame. Only an arena received as an `erg` or `dat` parameter is
//! the caller's storage and can be handed back (REQ-OWN-0002).

use crate::ast::{Argument, BindingOrigin, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::{Analyzer, canonical_type_name};
use crate::semantic::errors::{
    ArenaHolderError, LocalArenaEscape, SemanticError, SemanticErrorKind,
};
use crate::semantic::loans::loan_place_path;
use crate::semantic::state::OwnershipState;

/// A verb-local arena found in an expression, and the value that holds it.
#[derive(Clone, Debug)]
pub(crate) struct LocalArena {
    arena: String,
    holder: Option<String>,
    /// The depth of the scope that made it.
    depth: usize,
}

impl LocalArena {
    /// Names the outermost value that holds the arena.
    fn held_by(self, holder: String) -> Self {
        Self { holder: Some(holder), ..self }
    }

    fn escape(self, destination: Option<String>, span: SourceSpan) -> SemanticError {
        let error = ArenaHolderError::LocalArena(self.escape_to(destination));
        SemanticError { kind: SemanticErrorKind::ArenaHolder(error), span }
    }

    fn escape_to(self, destination: Option<String>) -> LocalArenaEscape {
        LocalArenaEscape { arena: self.arena, holder: self.holder, destination }
    }
}

impl Analyzer {
    /// REQ-OWN-0001: rejects returning an arena that this verb created, alone
    /// or inside a value that holds it. A returned `erg` or `dat` arena
    /// parameter is not local and stays accepted (REQ-OWN-0002).
    pub(in crate::semantic) fn reject_local_arena_return(
        &self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        match self.local_arena_in(expression) {
            Some(found) => Err(found.escape(None, span)),
            None => Ok(()),
        }
    }

    /// REQ-OWN-0001: rejects storing an arena that this verb created into a
    /// field or element of a parameter (`place` is the owner path and `suffix`
    /// the written field or index), because that storage belongs to the caller
    /// and would keep a pointer into the released frame of this verb.
    pub(in crate::semantic) fn reject_local_arena_in_parameter_place(
        &self,
        owner: &Expr,
        suffix: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(index) = self.root_binding_index(owner) else { return Ok(()) };
        if !self.parameter_bindings.contains(&index) {
            return Ok(());
        }
        match self.local_arena_in(value) {
            Some(found) => Err(found.escape(Some(format!("{}{suffix}", place_label(owner))), span)),
            None => Ok(()),
        }
    }

    /// REQ-OWN-0001, REQ-OWN-0002: assigning an arena this verb created to a
    /// whole parameter binding. An `erg` or `dat` parameter no longer names the
    /// caller's storage afterwards, so it can no longer be handed back. An
    /// `ins` holder parameter would keep the pointer, so it is E1077; an `ins`
    /// arena is not assigned at all (REQ-VIEW-0117).
    pub(in crate::semantic) fn check_local_arena_assignment(
        &mut self,
        binding_index: usize,
        name: &str,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(found) = self.local_arena_in(value) else { return Ok(()) };
        if self.is_arena_owner_parameter(binding_index) {
            self.reassigned_arena_parameters.insert(binding_index);
        } else if self.is_ins_parameter(binding_index) && !self.binding_is_bare_arena(binding_index)
        {
            return Err(found.escape(Some(name.to_owned()), span));
        }
        Ok(())
    }

    /// Gives the whole binding `name`, which holds arenas, the value `value`. Returns whether it
    /// keeps its storage: an `Arena[N]()` empties the arena that the binding holds, or held until
    /// it was dropped.
    /// REQ-CLEAN-0068
    pub(in crate::semantic) fn give_arena(
        &mut self,
        (index, name): (usize, &str),
        value: &Expr,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let held = self.binding_type_names[&index].clone();
        self.reject_replaced_loan(index, &held, span)?;
        let moved = self.model.bindings[index].ownership == OwnershipState::Moved;
        self.refill_arena((index, name.to_owned()), value, moved, span)
    }

    /// Gives the field `object.field` of a holder, whose replacement is planned, the value
    /// `value`.
    pub(in crate::semantic) fn replace_field_arena(
        &mut self,
        (object, field): (&Expr, &str),
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(held) = self.arena_field_type(object, field).cloned() else { return Ok(()) };
        let Some(index) = self.root_binding_index(object) else { return Ok(()) };
        self.reject_replaced_loan(index, &held, span)?;
        let destination = format!("{}.{field}", place_label(object));
        let moved = self.model.place_replacements.last().is_none_or(|place| place.span != span);
        self.refill_arena((index, destination), value, moved, span)?;
        self.replace_held_arena(index);
        Ok(())
    }

    /// Gives an element of `target`, of the type `element`, the value `value`. A placed value is
    /// copied into the element, which may outlive the arena; an element that is a view observes the
    /// value where it lies.
    /// REQ-OWN-0103
    pub(in crate::semantic) fn replace_element_arena(
        &mut self,
        target: &Expr,
        element: &TypeName,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(index) = self.root_binding_index(target) else { return Ok(()) };
        let name = self.model.bindings[index].name.clone();
        if !self.type_holds_arena(element) {
            let observes = element.reference_role.is_some();
            if let Some(arena) = self.binding_arena_provenance.get(&index)
                && self.binding_holds_arena(index)
            {
                self.reject_own_arena(
                    (index, *arena),
                    &loan_place_path(target),
                    (value, observes),
                    span,
                )?;
            }
            return match observes {
                true => self.validate_arena_provenance_target(index, &name, value, span),
                false => Ok(()),
            };
        }
        self.reject_replaced_loan(index, element, span)?;
        self.ensure_arena_references_inactive(index, &name, span)?;
        self.ensure_placed_owners_ended(index, span)?;
        let destination = format!("{}[..]", place_label(target));
        self.refill_arena((index, destination), value, false, span)?;
        self.replace_held_arena(index);
        Ok(())
    }

    /// The binding `index` holds another arena in one of its parts.
    fn replace_held_arena(&mut self, index: usize) {
        let replaced = self.binding_arena_provenance.remove(&index);
        self.replace_arena(index, replaced);
    }

    /// Stores `value` in a place of the binding `index` that holds an arena. An `Arena[N]()`
    /// empties the arena that the place has, unless that one moved away; any other value brings
    /// its own storage, which is made once for every turn of a loop, so it cannot leave the turn.
    /// Returns whether the arena is emptied.
    /// REQ-CLEAN-0068, REQ-OWN-0102
    fn refill_arena(
        &mut self,
        (index, destination): (usize, String),
        value: &Expr,
        moved: bool,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let fresh =
            matches!(value.ungrouped(), Expr::Call { callee, .. } if is_arena_constructor(callee));
        if fresh && !moved {
            return Ok(true);
        }
        let Some(made) = self.local_arena_in(value) else { return Ok(false) };
        let depth = self.binding_scope_depth[&index];
        let leaves = self.loop_boundaries.iter().any(|turn| depth <= *turn && *turn < made.depth);
        if !leaves {
            return Ok(false);
        }
        let error = ArenaHolderError::TurnArena(made.escape_to(Some(destination)));
        Err(SemanticError { kind: SemanticErrorKind::ArenaHolder(error), span })
    }

    fn binding_is_bare_arena(&self, index: usize) -> bool {
        self.binding_type_names.get(&index).is_some_and(|type_name| type_name.name == "Arena")
    }

    /// The arena this verb created that `expression` holds, if any: a fresh
    /// `Arena[N]()`, a struct literal, a payload, an arm of a conditional or a
    /// `?` that holds one, a call that gives one to its result, or a binding,
    /// or a part of one, that owns one.
    pub(in crate::semantic) fn local_arena_in(&self, expression: &Expr) -> Option<LocalArena> {
        match expression {
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. }
            | Expr::BufferLiteral { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
            | Expr::Cast { .. }
            | Expr::Borrow { .. } => None,
            Expr::Call { callee, .. } if is_arena_constructor(callee) => {
                let (arena, depth) = (format!("{callee}()"), self.scopes.len());
                Some(LocalArena { arena, holder: None, depth })
            }
            Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } => {
                self.local_arena_place(expression)
            }
            Expr::Grouping { expression, .. } | Expr::Try { expression, .. } => {
                self.local_arena_in(expression)
            }
            Expr::StructLit { name, fields, .. } => fields
                .iter()
                .find_map(|field| self.local_arena_in(&field.value))
                .map(|found| found.held_by(format!("{name} {{ .. }}"))),
            Expr::Call { callee, arguments, .. } if self.call_passes_arenas_on(expression) => self
                .local_arena_in_arguments(arguments)
                .map(|found| found.held_by(format!("{callee}(..)"))),
            Expr::Call { .. } => None,
            Expr::Constructor { variant, arguments, .. } => self
                .local_arena_in_arguments(arguments)
                .map(|found| found.held_by(format!("{variant}(..)"))),
            Expr::If { span, .. } | Expr::Case { span, .. } => {
                self.conditional_origin(*span).local_arena
            }
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
        }
    }

    /// A loaned argument (`ins`, `abs`) is not given to the result.
    fn local_arena_in_arguments(&self, arguments: &[Argument]) -> Option<LocalArena> {
        arguments
            .iter()
            .filter(|argument| !matches!(argument.role, Some(Role::Ins | Role::Abs)))
            .find_map(|argument| self.local_arena_in(&argument.expression))
    }

    /// A binding, or a part of one, that owns an arena (or a holder of one)
    /// and is not the caller's storage: of a local, or of a parameter that was
    /// assigned a local.
    fn local_arena_place(&self, place: &Expr) -> Option<LocalArena> {
        let index = self.root_binding_index(place)?;
        let holds = self.resolved_type_name(place).is_some_and(|ty| self.type_holds_arena(&ty));
        if !holds || !self.is_arena_owner(index) || self.is_arena_owner_parameter(index) {
            return None;
        }
        let depth = self.binding_scope_depth[&index];
        let arena = match self.model.bindings[index].origin {
            BindingOrigin::Written => place_label(place),
            BindingOrigin::Analysis | BindingOrigin::Read | BindingOrigin::Lowering => {
                let held = self.resolved_type_name(place).as_ref().map(canonical_type_name);
                held.unwrap_or_else(|| place_label(place))
            }
        };
        Some(LocalArena { arena, holder: None, depth })
    }

    /// Whether a call gives its arguments on to a result that holds an arena:
    /// the contextual `Some`, `Ok` and `Err`, or a verb whose result type holds
    /// one. A constructor passes its arguments on in `local_arena_in`.
    fn call_passes_arenas_on(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Call { callee, .. } if matches!(callee.as_str(), "Some" | "Ok" | "Err") => true,
            Expr::Call { resolved_type: Some(type_name), .. } => self.type_holds_arena(type_name),
            Expr::Call { .. } => self
                .resolved_type_name(expression)
                .is_some_and(|type_name| self.type_holds_arena(&type_name)),
            _ => false,
        }
    }
}

/// Whether a call names the arena constructor, `Arena[N]`.
fn is_arena_constructor(callee: &str) -> bool {
    callee.split_once('[').is_some_and(|(name, _)| name == "Arena")
}

/// A place as written, for diagnostics: `holder.inner.arena`, `items[..]`.
fn place_label(place: &Expr) -> String {
    match place {
        Expr::Identifier { name, .. } => name.clone(),
        Expr::FieldAccess { object, field, .. } => format!("{}.{field}", place_label(object)),
        Expr::Index { target, .. } => format!("{}[..]", place_label(target)),
        _ => "the place".to_owned(),
    }
}
