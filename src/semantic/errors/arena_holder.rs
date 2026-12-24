//! Arena holder errors: a struct field that holds an arena, the rule that a
//! holder cannot hold a view of a value of its own arena (ADR-0130, `E1148`, `E1149`) and
//! the rule that an arena a verb creates stays in the verb (REQ-OWN-0001,
//! `E1077`).

use super::local_arena::LocalArenaEscape;

/// Semantic errors raised by the declaration or the use of a struct that holds
/// an arena, or by an arena that leaves the verb that created it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ArenaHolderError {
    /// A struct field of an arena type that is not `erg`.
    FieldRole { struct_name: String, field: String },
    /// A field of an arena holder that holds a view of a value placed in the
    /// holder's own arena.
    SelfReference { holder: String, field: String },
    /// An arena that a verb created leaves the verb (E1077).
    LocalArena(LocalArenaEscape),
    /// An arena that a turn of a loop makes is stored in a place that outlives the turn (E1077).
    TurnArena(LocalArenaEscape),
    /// An arena that the caller lent with `ins` is replaced (E1079).
    LentArena { arena: String },
    /// A value that holds an arena is lent to a generic verb, which may replace it (E1079).
    GenericLoan { argument: String, callee: String },
}
