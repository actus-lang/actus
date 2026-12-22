use std::fmt::{Display, Formatter};

/// A catalog that cannot be read: the URL of `search.json` and the problem.
///
/// REQ-CLI-0025
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogError {
    url: String,
    problem: String,
}

impl CatalogError {
    pub(super) fn new(url: &str, problem: impl Into<String>) -> Self {
        Self { url: url.to_owned(), problem: problem.into() }
    }
}

impl Display for CatalogError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.url, self.problem)
    }
}

impl std::error::Error for CatalogError {}
