//! Where the owners of a body end. The builder says where the storage of each local ends and where
//! a place takes another value; what is still there then has to end first, and only the paths of
//! the finished body say what that is.

use crate::ast::{DispatchMode, Role};
use crate::mira::action::{
    Argument, Operand, Origin, Parameter, Source, Statement, StatementKind, TerminatorKind,
};
use crate::mira::body::{Body, LocalId, LocalKind};
use crate::mira::declarations::Declarations;
use crate::mira::ends::{Ending, Ends};
use crate::mira::holdings::{Walk, at_entries};
use crate::semantic::{Callee, LanguageAction};

/// `body` with an end for every owner that still holds something where its storage ends, where its
/// place takes another value, or where the body returns. The one that came last ends first.
/// REQ-CG-0112
pub(super) fn with_ends(body: Body, types: &Declarations<'_>) -> Body {
    let ends = Ends::of(types, &body);
    let mut blocks = body.blocks.clone();
    for (block, entry) in blocks.iter_mut().zip(at_entries(&ends)) {
        let Some(locals) = entry else { continue };
        let mut walk = Walk { body: &body, ends: &ends, locals, faults: Vec::new() };
        let mut statements = Vec::new();
        for statement in std::mem::take(&mut block.statements) {
            let Statement { kind, source } = &statement;
            let (ending, stands) = match kind {
                StatementKind::StorageDead(local) => (walk.owned_by(*local), true),
                StatementKind::Assign { target, .. } => (walk.replaced(target), true),
                StatementKind::End(place) => match walk.parts_of_end(place) {
                    Some(parts) => (parts, false),
                    None => (Vec::new(), true),
                },
                StatementKind::StorageLive(_) | StatementKind::Free(_) => (Vec::new(), true),
            };
            statements.extend(ending.into_iter().map(|ending| ended(ending, *source)));
            walk.statement(kind);
            if stands {
                statements.push(statement);
            }
        }
        if let Some(emptied) = emptied_arena(&walk, &block.terminator.kind) {
            block.terminator.kind = emptied;
        }
        if block.terminator.kind == TerminatorKind::Return {
            let end = body.span;
            let source =
                Source { span: block.terminator.source.span, origin: Origin::ScopeEnd(end) };
            let parameters = body.locals.iter().enumerate().rev();
            let parameters = parameters
                .filter(|(_, local)| matches!(local.kind, LocalKind::Parameter { .. }))
                .flat_map(|(place, _)| walk.owned_by(LocalId(place)));
            statements.extend(parameters.map(|ending| ended(ending, source)));
        }
        block.statements = statements;
    }
    Body { blocks, ..body }
}

/// The action that empties the arena at the place that takes a new one from `terminator`. Where
/// the place holds no arena, it gets new storage.
/// REQ-CLEAN-0068
fn emptied_arena(walk: &Walk<'_>, terminator: &TerminatorKind) -> Option<TerminatorKind> {
    let TerminatorKind::Call { callee, result: Some(place), next, .. } = terminator else {
        return None;
    };
    let is_new = *callee == Callee::Language(LanguageAction::MakeArena);
    if !is_new || walk.replaced(place).is_empty() {
        return None;
    }
    let arena = place.slot(walk.body)?;
    let parameter =
        Parameter { role: Some(Role::Ins), ty: arena.ty, dispatch: DispatchMode::Static };
    Some(TerminatorKind::Call {
        callee: Callee::Language(LanguageAction::EmptyArena),
        arguments: vec![Argument { operand: Operand::Lent(place.clone()), parameter }],
        result: None,
        next: *next,
    })
}

fn ended(ending: Ending, source: Source) -> Statement {
    let kind = match ending {
        Ending::Value(place) => StatementKind::End(place),
        Ending::Block(place) => StatementKind::Free(place),
    };
    Statement { kind, source }
}
