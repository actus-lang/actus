//! A declaration takes a name that the language keeps for itself.

/// The declared name, and what it is in the language.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReservedName {
    /// REQ-TYPE-0092 (`E1022`): a verb with the name of a constructor, such as `Ok`.
    Constructor(String),
    /// REQ-CLEAN-0009 (`E1022`): a free verb `drop`, with the type of its receiver when it has the
    /// one parameter `ins self`.
    Drop { cleanup_type: Option<String> },
    /// REQ-CLEAN-0106 (`E1055`): a role with the name of a role that the language declares.
    Role(String),
}
