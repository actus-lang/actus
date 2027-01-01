//! Which participant a name names, and where the storage of each one begins and ends.

use crate::ast::{Role, TypeId};
use crate::lexer::SourceSpan;
use crate::mira::action::{Origin, StatementKind};
use crate::mira::body::{Local, LocalId, LocalKind};

use super::bodies::{BodyBuilder, Stop, role_of};
use super::choices::staying;

/// A scope that is open.
pub(super) struct Scope {
    span: SourceSpan,
    names: Vec<(String, LocalId)>,
    /// The locals whose storage began in the scope, in that order.
    storage: Vec<LocalId>,
}

impl Scope {
    pub(super) fn new(span: SourceSpan, names: Vec<(String, LocalId)>) -> Self {
        Self { span, names, storage: Vec::new() }
    }
}

impl BodyBuilder<'_> {
    /// The participant that `name` names here: the last one that was declared.
    pub(super) fn named(&self, name: &str) -> Option<LocalId> {
        let named = self.scopes.iter().rev().flat_map(|scope| scope.names.iter().rev());
        named.into_iter().find(|(declared, _)| declared == name).map(|(_, local)| *local)
    }

    /// `name` names `local` until the innermost scope ends.
    pub(super) fn name(&mut self, name: &str, local: LocalId) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.names.push((name.to_owned(), local));
        }
    }

    /// Writes what `build` does in a scope of its own, at whose end the storage of its locals
    /// ends, the last one first.
    /// REQ-CG-0103
    pub(super) fn in_scope(
        &mut self,
        span: SourceSpan,
        build: impl FnOnce(&mut Self) -> Result<(), Stop>,
    ) -> Result<(), Stop> {
        let (scope, built) = self.within(span, build);
        staying(built)?;
        self.end_storage(&scope);
        Ok(())
    }

    /// Writes what `build` does in a scope of its own and gives the scope back. The storage of its
    /// locals has to end on every path that goes on.
    pub(super) fn within(
        &mut self,
        span: SourceSpan,
        build: impl FnOnce(&mut Self) -> Result<(), Stop>,
    ) -> (Scope, Result<(), Stop>) {
        let depth = self.scopes.len();
        self.scopes.push(Scope::new(span, Vec::new()));
        let built = build(self);
        let scope = self.scopes.split_off(depth).swap_remove(0);
        (scope, built)
    }

    /// Ends the storage of the locals of every scope from the innermost one to the one at `outer`,
    /// on the path that leaves them all.
    /// REQ-CG-0103
    pub(super) fn leave_scopes(&mut self, outer: usize) {
        let scopes = self.scopes.split_off(outer);
        scopes.iter().rev().for_each(|scope| self.end_storage(scope));
        self.scopes.extend(scopes);
    }

    /// Ends the storage of the locals of `scope` on the path that is open, the last one first.
    /// REQ-CG-0103
    pub(super) fn end_storage(&mut self, scope: &Scope) {
        let end = SourceSpan::new(scope.span.end, scope.span.end);
        for local in scope.storage.iter().rev() {
            self.act(StatementKind::StorageDead(*local), end, Origin::ScopeEnd(scope.span));
        }
    }

    /// A new participant of the innermost scope, whose storage begins here.
    /// REQ-CG-0098
    pub(super) fn local(
        &mut self,
        kind: LocalKind,
        (ty, role): (TypeId, Role),
        span: SourceSpan,
    ) -> LocalId {
        let local = LocalId(self.body.locals.len());
        let role = role_of(&self.body, ty, role);
        self.body.locals.push(Local { kind, ty, role, span });
        self.act(StatementKind::StorageLive(local), span, Origin::Written);
        if let Some(scope) = self.scopes.last_mut() {
            scope.storage.push(local);
        }
        local
    }
}
