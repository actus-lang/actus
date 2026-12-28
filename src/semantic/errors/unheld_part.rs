//! A part of a new value that a view observes for longer than the statement (`E1010`, `E1160`).

/// REQ-VIEW-0127: a part of a value that no participant holds, so that it ends with the statement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnheldPart {
    /// The path of the part, such as `mk().note`.
    pub path: String,
    /// The type of the whole value, such as `Shelf`.
    pub whole: String,
}

/// REQ-VIEW-0127: the part and who would observe it after the end of the value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnheldObservation {
    pub part: UnheldPart,
    pub observer: PartObserver,
}

/// Who would observe a part of a value that has ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PartObserver {
    /// The `abs` binding with this name.
    Binding(String),
    /// The `abs` field, payload or element, as the message names it.
    Slot(String),
}
