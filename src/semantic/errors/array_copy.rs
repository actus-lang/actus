//! An array that a program reads as if it were copied (ADR-0124): it moves
//! where it is stored or given away (REQ-OWN-0035), and `copy(value: abs xs)`
//! is what copies it (REQ-COPY-0025).

/// What an array needs so that the program can do what it does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ArrayCopyError {
    /// A use of the array that the binding `name` held before it moved (`E1005`).
    UseAfterMove {
        name: String,
        /// The type of its elements that has to be `meta copy` before it can be copied, when it
        /// is not a copy type.
        element: Option<String>,
        /// Whether a turn of a loop before moved it.
        in_turn_before: bool,
    },
    /// `copy` of an array whose elements, of the type `element`, are not copied (`E1021`).
    Elements { element: String },
}
