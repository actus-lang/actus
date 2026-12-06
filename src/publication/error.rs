use std::fmt::{Display, Formatter};

/// A publication that was refused or failed: the gate that refused it and why.
///
/// REQ-PKG-0052
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishError {
    gate: &'static str,
    message: String,
}

impl PublishError {
    pub(super) fn new(gate: &'static str, message: impl Into<String>) -> Self {
        Self { gate, message: message.into() }
    }

    /// The gate that stopped the publication, such as `check --strict`,
    /// `interface` or `look-alike name`.
    pub fn gate(&self) -> &str {
        self.gate
    }
}

impl Display for PublishError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "publication refused at the gate `{}`: {}", self.gate, self.message)
    }
}

impl std::error::Error for PublishError {}
