//! An owner whose drop contract cannot run where the owner ends, because a part of it left (`E1175`).

/// REQ-CLEAN-0107: the value that ends, and the part that was taken out and not put back.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndedWithoutPart {
    pub owner: EndedOwner,
    /// The type of the value, whose drop contract acts, such as `Page`.
    pub type_name: String,
    /// The path of the part inside the value, such as `text`.
    pub part: String,
}

/// Where an owner stands that ends without a part.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EndedOwner {
    /// In a place, such as `w` or `w.inner`.
    Place(String),
    /// In the binding that a `case dat` hands to its arm, whose pattern takes the part.
    Subject(String),
    /// In no place: a new value that no participant holds.
    Unheld,
}
