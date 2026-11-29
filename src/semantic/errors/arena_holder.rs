//! Arena holder errors: a struct field that holds an arena, the rule that a
//! holder cannot hold a value of its own arena (ADR-0130, `E1148`, `E1149`) and
//! the rule that an arena a verb creates stays in the verb (REQ-OWN-0001,
//! `E1077`).

use super::local_arena::LocalArenaEscape;

/// Semantic errors raised by the declaration or the use of a struct that holds
/// an arena, or by an arena that leaves the verb that created it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ArenaHolderError {
    /// A struct field of an arena type that is not `erg`.
    FieldRole { struct_name: String, field: String },
    /// A field of an arena holder that holds a value placed in the holder's
    /// own arena, or a view of one.
    SelfReference { holder: String, field: String },
    /// An arena that a verb created leaves the verb (E1077).
    LocalArena(LocalArenaEscape),
}
