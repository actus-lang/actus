//! Void place faults: something is written or read where a place of the type `Void` holds
//! nothing (ADR-0154). All of them are `E1141`.

/// What a program writes for, or reads from, a place of the type `Void`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VoidPlaceFault {
    /// REQ-DIAG-0031: an argument written for a `Void` payload slot.
    SlotArgument {
        /// The constructor as the message names it, like `Result.Ok`.
        constructor: String,
        /// The position or the name of the slot.
        slot: String,
    },
    /// REQ-DIAG-0032: a sub-pattern written for a `Void` payload slot.
    SlotPattern {
        /// The variant as the message names it, like `Result.Ok`.
        variant: String,
        /// The position or the name of the slot.
        slot: String,
    },
    /// REQ-DIAG-0033: a place of the type `Void` is read where a value is taken.
    Read,
}
