//! Void place faults: a place is declared with the type `Void`, or something is written or read
//! where a place of that type holds nothing (ADR-0154). All of them are `E1141`.

/// A place that a program declares for a participant or for a value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeclaredPlace {
    /// A parameter of a verb, by its name.
    Parameter(String),
    /// A local binding, by its name.
    Binding(String),
    /// A field of a struct.
    Field {
        /// The struct that declares the field.
        structure: String,
        /// The name of the field.
        field: String,
    },
    /// A constant, by its name.
    Constant(String),
    /// The elements of an array.
    Elements,
}

/// What a program declares, writes for, or reads from, a place of the type `Void`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VoidPlaceFault {
    /// REQ-DIAG-0034: a place declared with the type `Void`.
    Declared(DeclaredPlace),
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
