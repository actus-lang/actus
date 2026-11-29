//! A failure of `actus test` that is printed as one line.
//!
//! A failure that renders a diagnostic carries the diagnostic's code beside
//! the line, so the closing `actus explain` hint can name it without reading
//! the rendered text. Every other failure has no code.

use std::fmt;

/// The line to print for a failure and, when it renders a diagnostic, that
/// diagnostic's code.
#[derive(Clone, Debug)]
pub(super) struct TestFailure {
    message: String,
    code: Option<String>,
}

impl TestFailure {
    /// A failure that renders the diagnostic with `code`.
    pub(super) fn coded(message: String, code: &str) -> Self {
        Self { message, code: Some(code.to_owned()) }
    }

    /// The code of the diagnostic this failure renders, if any.
    pub(super) fn code(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// The same failure with `suffix` after its line.
    pub(super) fn suffixed(self, suffix: &str) -> Self {
        Self { message: format!("{}{suffix}", self.message), code: self.code }
    }

    /// The same failure with `prefix` in front of its line.
    pub(super) fn prefixed(self, prefix: &str) -> Self {
        Self { message: format!("{prefix}{}", self.message), code: self.code }
    }
}

impl From<String> for TestFailure {
    fn from(message: String) -> Self {
        Self { message, code: None }
    }
}

impl fmt::Display for TestFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}
