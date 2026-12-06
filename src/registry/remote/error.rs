use std::fmt::{Display, Formatter};

/// A registry file that cannot be read or is not valid. It names the URL of
/// the file, the line when the problem is in one line of an index file, and
/// the problem.
///
/// REQ-PKG-0016
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexError {
    url: String,
    line: Option<usize>,
    problem: String,
    missing: bool,
}

impl IndexError {
    pub(super) fn new(url: &str, problem: impl Into<String>) -> Self {
        Self { url: url.to_owned(), line: None, problem: problem.into(), missing: false }
    }

    /// The error of a source that does not list the package at `url`. A
    /// registry that does not serve a file is reported this way, and
    /// [`IndexError::is_missing`] is true for it.
    pub fn not_served(url: &str) -> Self {
        Self::new(url, "not found in the registry").missing()
    }

    /// The error of a registry that `--offline` does not allow reading.
    pub fn offline(registry_url: &str) -> Self {
        Self::new(registry_url, "--offline does not allow reading a registry over the network")
    }

    pub(super) fn at_line(mut self, line: usize) -> Self {
        self.line = Some(line);
        self
    }

    pub(super) fn missing(mut self) -> Self {
        self.missing = true;
        self
    }

    /// The URL of the file the problem is about.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The line of the index file, counted from 1, when the problem is in one.
    pub fn line(&self) -> Option<usize> {
        self.line
    }

    /// True when the registry does not serve the file at all, as opposed to a
    /// file that is served but cannot be read or is not valid.
    pub fn is_missing(&self) -> bool {
        self.missing
    }
}

impl Display for IndexError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(formatter, "{} line {line}: {}", self.url, self.problem),
            None => write!(formatter, "{}: {}", self.url, self.problem),
        }
    }
}

impl std::error::Error for IndexError {}
