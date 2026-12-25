/// REQ-TYPE-0083 (`E1083`): a const parameter that is the capacity of an array and gets a number
/// that no array has as its capacity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandedCapacity {
    /// The type or the generic verb that declares the parameter, as a message names it.
    pub giver: String,
    /// The name of the parameter.
    pub parameter: String,
    /// The number that it gets.
    pub number: String,
}
