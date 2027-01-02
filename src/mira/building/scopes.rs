//! Which participant a name names, and where the storage of each one begins and ends.

use crate::ast::{Role, TypeId};
use crate::lexer::SourceSpan;
use crate::mira::action::{Origin, Source, Statement, StatementKind};
use crate::mira::body::{Block, BlockId, Local, LocalId, LocalKind};

use super::actions::OpenBlock;
use super::bodies::{BodyBuilder, Stop, role_of};
use super::choices::staying;

/// A scope that is open.
pub(super) struct Scope {
    span: SourceSpan,
    names: Vec<(String, LocalId)>,
    /// The locals whose storage began in the scope, in that order.
    storage: Vec<LocalId>,
    /// What the arm of a `case dat` holds without a name. It ends before the locals.
    /// REQ-CG-0112
    unnamed: Vec<LocalId>,
    /// The turn that the scope is, by its place in the turns of the body.
    turn: Option<usize>,
}

impl Scope {
    pub(super) fn new(span: SourceSpan, names: Vec<(String, LocalId)>) -> Self {
        Self { span, names, storage: Vec::new(), unnamed: Vec::new(), turn: None }
    }
}

/// A place between two actions: the block, and how many of its actions come before.
type Position = (BlockId, usize);

/// The turn of a loop, or the block of the body. A temporary that lasts as long as it does is
/// known only where a view needs it, and by then a path may have left the turn: its storage is
/// written when the body is complete.
/// REQ-CG-0113
pub(super) struct Turn {
    span: SourceSpan,
    begin: Position,
    /// Where each path that leaves the turn has ended the locals of its scope.
    exits: Vec<Position>,
    lasting: Vec<LocalId>,
}

impl Turn {
    /// The beginnings and the ends of the storage of what lasts in `turns`, and where they stand
    /// in the blocks of the body, whose locals are `locals`.
    fn storage(turns: &[Self], locals: &[Local]) -> Vec<(Position, Statement)> {
        let mut written = Vec::new();
        // A path that leaves two turns at one place leaves the inner one first.
        for turn in turns.iter().rev() {
            for local in &turn.lasting {
                let source = Source { span: locals[local.0].span, origin: Origin::Written };
                let kind = StatementKind::StorageLive(*local);
                written.push((turn.begin, Statement { kind, source }));
            }
            let end = SourceSpan::new(turn.span.end, turn.span.end);
            let source = Source { span: end, origin: Origin::ScopeEnd(turn.span) };
            for exit in &turn.exits {
                let ends =
                    turn.lasting.iter().rev().map(|local| StatementKind::StorageDead(*local));
                written.extend(ends.map(|kind| (*exit, Statement { kind, source })));
            }
        }
        written.sort_by_key(|((block, place), _)| (block.0, *place));
        written
    }

    /// Writes the storage of what lasts in `turns` into `blocks`, the complete blocks of the body.
    /// REQ-CG-0103, REQ-CG-0113
    pub(super) fn write_storage(turns: &[Self], locals: &[Local], blocks: &mut [Block]) {
        for ((block, place), statement) in Self::storage(turns, locals).into_iter().rev() {
            blocks[block.0].statements.insert(place, statement);
        }
    }
}

/// How long a temporary has its storage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stay {
    /// Until the innermost scope ends.
    Scope,
    /// Until the turn of the innermost loop ends, or the body: a view that outlives its statement
    /// observes what the temporary holds.
    /// REQ-CLEAN-0093
    Turn,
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
        let begin = self.open.as_ref().map(OpenBlock::position);
        let turn = begin.filter(|_| depth == self.turn_scope()).map(|begin| {
            self.turns.push(Turn { span, begin, exits: Vec::new(), lasting: Vec::new() });
            self.turns.len() - 1
        });
        self.scopes.push(Scope { turn, ..Scope::new(span, Vec::new()) });
        let built = build(self);
        let scope = self.scopes.split_off(depth).swap_remove(0);
        (scope, built)
    }

    /// The place of the scope that is the turn of the innermost loop, or the block of the body: the
    /// outermost scope holds the parameters, and that block is the one in it.
    fn turn_scope(&self) -> usize {
        self.loops.last().map_or(1, |innermost| innermost.scopes)
    }

    /// Ends the storage of the locals of every scope from the innermost one to the one at `outer`,
    /// on the path that leaves them all.
    /// REQ-CG-0103
    pub(super) fn leave_scopes(&mut self, outer: usize) {
        let scopes = self.scopes.split_off(outer);
        scopes.iter().rev().for_each(|scope| self.end_storage(scope));
        self.scopes.extend(scopes);
    }

    /// Ends the storage of the locals of `scope` on the path that is open, the last one first, and
    /// before them what the scope holds without a name.
    /// REQ-CG-0103, REQ-CG-0112
    pub(super) fn end_storage(&mut self, scope: &Scope) {
        let end = SourceSpan::new(scope.span.end, scope.span.end);
        for local in scope.storage.iter().chain(&scope.unnamed).rev() {
            self.act(StatementKind::StorageDead(*local), end, Origin::ScopeEnd(scope.span));
        }
        if let (Some(turn), Some(open)) = (scope.turn, &self.open) {
            self.turns[turn].exits.push(open.position());
        }
    }

    /// A new participant of the innermost scope, whose storage begins here.
    /// REQ-CG-0098
    pub(super) fn local(
        &mut self,
        kind: LocalKind,
        held: (TypeId, Role),
        span: SourceSpan,
    ) -> LocalId {
        let local = self.declared(kind, held, span);
        self.act(StatementKind::StorageLive(local), span, Origin::Written);
        if let Some(scope) = self.scopes.last_mut() {
            scope.storage.push(local);
        }
        local
    }

    /// A new local like the one before, for what is read of a place that keeps its value. It owns
    /// nothing.
    /// REQ-CG-0071, REQ-CG-0116
    pub(super) fn read_local(&mut self, kind: LocalKind, ty: TypeId, span: SourceSpan) -> LocalId {
        let local = self.local(kind, (ty, Role::Erg), span);
        self.body.locals[local.0].role = None;
        local
    }

    /// A new temporary that has its storage as long as `stay` says.
    /// REQ-CG-0098, REQ-CG-0113
    pub(super) fn temporary(
        &mut self,
        stay: Stay,
        held: (TypeId, Role),
        span: SourceSpan,
    ) -> LocalId {
        let turn = self.scopes.get(self.turn_scope()).and_then(|scope| scope.turn);
        let Some(turn) = turn.filter(|_| stay == Stay::Turn) else {
            return self.local(LocalKind::Temporary, held, span);
        };
        let local = self.declared(LocalKind::Temporary, held, span);
        self.turns[turn].lasting.push(local);
        local
    }

    /// A participant without a name that the innermost scope, the arm of a `case dat`, takes over.
    /// It ends before the locals of the arm.
    /// REQ-CG-0112
    pub(super) fn unnamed(&mut self, held: (TypeId, Role), span: SourceSpan) -> LocalId {
        let local = self.declared(LocalKind::Temporary, held, span);
        self.act(StatementKind::StorageLive(local), span, Origin::Written);
        if let Some(scope) = self.scopes.last_mut() {
            scope.unnamed.push(local);
        }
        local
    }

    fn declared(
        &mut self,
        kind: LocalKind,
        (ty, role): (TypeId, Role),
        span: SourceSpan,
    ) -> LocalId {
        let local = LocalId(self.body.locals.len());
        let role = role_of(&self.body, ty, role);
        self.body.locals.push(Local { kind, ty, role, span });
        local
    }
}
