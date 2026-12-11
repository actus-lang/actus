/// REQ-TYPE-0038 (`E1170`): a type whose values take more bytes than a value can.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OversizedValue {
    pub type_name: String,
    pub bytes: u128,
    /// The generic verb whose call makes the type, as a message names it.
    pub verb: Option<String>,
}
