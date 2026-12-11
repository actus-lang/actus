/// REQ-TYPE-0037 (`E1171`): a call whose instances of a generic verb have no end.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndlessInstances {
    /// The generic verb that is called.
    pub verb: String,
    /// The type that the call gives it.
    pub type_name: String,
    /// The type parameter of the calling verb that the type holds.
    pub parameter: String,
}
