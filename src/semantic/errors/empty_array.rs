/// REQ-TYPE-0083 (`E1083`): a const parameter that is the capacity of an array and is 0.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmptyArray {
    /// The type or the generic verb that declares the parameter, as a message names it.
    pub giver: String,
    /// The name of the parameter.
    pub capacity: String,
}
