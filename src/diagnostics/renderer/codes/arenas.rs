//! What the diagnostics of arenas say (ADR-0030, ADR-0130).

use crate::semantic::{ArenaHolderError, LocalArenaEscape, SemanticErrorKind};

/// The messages of arenas and of the values placed in them.
pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::InvalidArenaCapacity { capacity } => {
            format!("arena capacity `{capacity}` must be a positive compile-time byte count")
        }
        SemanticErrorKind::ArenaReferenceEscape { name } => {
            format!("arena-derived reference `{name}` cannot escape its arena scope")
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::LocalArena(escape)) => {
            local_arena_escape_message(escape)
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::TurnArena(escape)) => {
            turn_arena_message(escape)
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::LentArena { arena }) => {
            format!(
                "cannot replace arena `{arena}`, which is lent with `ins`: its owner may have placed values in it"
            )
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::GenericLoan { argument, callee }) => {
            format!(
                "`{argument}` holds an arena and cannot be lent with `ins` to the generic verb `{callee}`, which may replace it"
            )
        }
        SemanticErrorKind::CrossArenaReference { name } => {
            format!("value `{name}` belongs to a different arena provenance")
        }
        SemanticErrorKind::ArenaReferenceLive { arena, reference } => {
            format!("cannot move or drop arena `{arena}` while reference `{reference}` is live")
        }
        SemanticErrorKind::ArenaReferenceReleased { arena, reference } => {
            format!("`{reference}` is used after arena `{arena}` was moved or dropped")
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::FieldRole { struct_name, field }) => {
            format!(
                "field `{field}` of `{struct_name}` holds an arena, so it must be declared `erg`"
            )
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference { holder, field }) => {
            format!(
                "field `{field}` of `{holder}` cannot hold a value placed in the arena of `{holder}` or a view of one"
            )
        }
        _ => return None,
    };
    Some(message)
}

/// The E1077 message for an arena a verb created that leaves the verb: it
/// names the arena, the holder that holds it and the place it is stored into.
fn local_arena_escape_message(escape: &LocalArenaEscape) -> String {
    let arena = &escape.arena;
    let subject = match &escape.holder {
        Some(holder) => format!("`{holder}` holds arena `{arena}`, which is local to this verb"),
        None => format!("arena `{arena}` is local to this verb"),
    };
    match &escape.destination {
        Some(destination) => {
            format!("{subject}, and cannot be stored into `{destination}`, which the caller owns")
        }
        None => format!("{subject}, and cannot be returned"),
    }
}

fn turn_arena_message(escape: &LocalArenaEscape) -> String {
    let arena = &escape.arena;
    let subject = match &escape.holder {
        Some(holder) => format!("`{holder}` holds arena `{arena}`, which a turn of the loop makes"),
        None => format!("arena `{arena}` is made by a turn of the loop"),
    };
    let destination = escape.destination.as_deref().unwrap_or("the place");
    format!("{subject}, and cannot be stored into `{destination}`, which outlives the turn")
}
