//! Arena holder errors: a struct field that holds an arena and the rule that a
//! holder cannot hold a value of its own arena (ADR-0130, `E1148`, `E1149`).

/// Semantic errors raised by the declaration or the use of a struct that holds
/// an arena.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ArenaHolderError {
    /// A struct field of an arena type that is not `erg`.
    FieldRole { struct_name: String, field: String },
    /// A field of an arena holder that holds a value placed in the holder's
    /// own arena, or a view of one.
    SelfReference { holder: String, field: String },
}
