//! Arenas that a verb creates stay in that verb (ADR-0030, REQ-OWN-0001).
//!
//! The storage of `Arena[N]()` is a slot of the frame of the verb that
//! evaluates it on both back ends, so an arena that leaves the verb refers into
//! a released frame. Only an arena received as an `erg` or `dat` parameter is
//! the caller's storage and can be handed back (REQ-OWN-0002).

use crate::ast::{Argument, CaseBody, Expr, Role, Stmt};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{
    ArenaHolderError, LocalArenaEscape, SemanticError, SemanticErrorKind,
};

/// A verb-local arena found in an expression, and the value that holds it.
pub(in crate::semantic) struct LocalArena {
    arena: String,
    holder: Option<String>,
}

impl LocalArena {
    /// Names the outermost value that holds the arena.
    fn held_by(self, holder: String) -> Self {
        Self { arena: self.arena, holder: Some(holder) }
    }

    fn escape(self, destination: Option<String>, span: SourceSpan) -> SemanticError {
        let (arena, holder) = (self.arena, self.holder);
        let escape = LocalArenaEscape { arena, holder, destination };
        SemanticError {
            kind: SemanticErrorKind::ArenaHolder(ArenaHolderError::LocalArena(escape)),
            span,
        }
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
    /// `ins` arena parameter is unaffected: the assignment releases the caller's
    /// arena in place and binds the new one to the callee's own name only. An
    /// `ins` holder parameter would keep the pointer, so it is E1077.
    /// REQ-CLEAN-0069: assigning a new arena to an `ins` arena parameter stays accepted.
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

    fn binding_is_bare_arena(&self, index: usize) -> bool {
        self.binding_type_names.get(&index).is_some_and(|type_name| type_name.name == "Arena")
    }

    /// The arena this verb created that `expression` holds, if any: a fresh
    /// `Arena[N]()`, a struct literal or an enum payload that holds one, a
    /// call that gives one to its result, or a binding that owns one.
    fn local_arena_in(&self, expression: &Expr) -> Option<LocalArena> {
        match expression {
            Expr::Call { callee, .. } if is_arena_constructor(callee) => {
                Some(LocalArena { arena: format!("{callee}()"), holder: None })
            }
            Expr::Identifier { name, span } => self.local_arena_binding(name, *span),
            Expr::Grouping { expression, .. } => self.local_arena_in(expression),
            Expr::StructLit { name, fields, .. } => fields
                .iter()
                .find_map(|field| self.local_arena_in(&field.value))
                .map(|found| found.held_by(format!("{name} {{ .. }}"))),
            Expr::Call { callee, arguments, .. } if self.call_passes_arenas_on(expression) => self
                .local_arena_in_arguments(arguments)
                .map(|found| found.held_by(format!("{callee}(..)"))),
            Expr::MethodCall { method, arguments, .. }
                if self.call_passes_arenas_on(expression) =>
            {
                self.local_arena_in_arguments(arguments)
                    .map(|found| found.held_by(format!("{method}(..)")))
            }
            Expr::Constructor { variant, arguments, .. } => self
                .local_arena_in_arguments(arguments)
                .map(|found| found.held_by(format!("{variant}(..)"))),
            Expr::Case { branches, .. } => branches.iter().find_map(|branch| match &branch.body {
                CaseBody::Expression(value) => self.local_arena_in(value),
                CaseBody::Block(block) => {
                    block.statements.iter().find_map(|statement| match statement {
                        Stmt::Return { value: Some(value), .. }
                        | Stmt::Expression { expression: value, .. } => self.local_arena_in(value),
                        _ => None,
                    })
                }
            }),
            _ => None,
        }
    }

    /// A loaned argument (`ins`, `abs`) is not given to the result.
    fn local_arena_in_arguments(&self, arguments: &[Argument]) -> Option<LocalArena> {
        arguments
            .iter()
            .filter(|argument| !matches!(argument.role, Some(Role::Ins | Role::Abs)))
            .find_map(|argument| self.local_arena_in(&argument.expression))
    }

    /// A binding that owns an arena (or a holder of one) and is not the
    /// caller's storage: a local, or a parameter that was assigned a local.
    fn local_arena_binding(&self, name: &str, span: SourceSpan) -> Option<LocalArena> {
        let index = self.binding(name, span).ok()?;
        let owns = matches!(self.model.bindings[index].role, Role::Erg | Role::Dat)
            && self.binding_holds_arena(index);
        let caller_storage = self.is_arena_owner_parameter(index);
        (owns && !caller_storage).then(|| LocalArena { arena: name.to_owned(), holder: None })
    }

    /// Whether a call gives its arguments on to a result that holds an arena:
    /// the contextual `Some`, `Ok` and `Err`, or a verb whose result type holds
    /// one. A constructor passes its arguments on in `local_arena_in`.
    fn call_passes_arenas_on(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Call { callee, .. } if matches!(callee.as_str(), "Some" | "Ok" | "Err") => true,
            Expr::Call { resolved_type: Some(type_name), .. }
            | Expr::MethodCall { resolved_type: Some(type_name), .. } => {
                self.type_holds_arena(type_name)
            }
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
