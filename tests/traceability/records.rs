//! Plain data shared by the scanners, the checks and the report.

/// A text file read from the repository, with its `/`-separated path
/// relative to the repository root.
#[derive(Clone, Debug)]
pub struct SourceText {
    /// Relative path, always with `/` separators.
    pub path: String,
    /// Full file contents.
    pub text: String,
}

/// One problem the checker reports.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct Violation {
    /// Relative path of the file with the problem.
    pub path: String,
    /// One-based line of the problem.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

impl Violation {
    /// Builds a violation at `path:line`.
    pub fn new(path: &str, line: usize, message: impl Into<String>) -> Self {
        Self { path: path.to_owned(), line, message: message.into() }
    }
}

/// A requirement defined in an ADR.
#[derive(Clone, Debug)]
pub struct Definition {
    /// The identifier, such as `REQ-OWN-0001`.
    pub identifier: String,
    /// The ADR or commit that retired the rule, when it is retired.
    pub retired_by: Option<String>,
    /// The ADR file.
    pub path: String,
    /// The line of the definition.
    pub line: usize,
}

/// A mention of a requirement, without brackets, in an ADR.
#[derive(Clone, Debug)]
pub struct Reference {
    /// The identifier mentioned.
    pub identifier: String,
    /// The ADR file.
    pub path: String,
    /// The line of the mention.
    pub line: usize,
}

/// A test that cites a requirement.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct TestCitation {
    /// The requirement cited; not serialized, the report keys on it.
    #[serde(skip)]
    pub identifier: String,
    /// The file of the test.
    pub path: String,
    /// The line of the test function or verb.
    pub line: usize,
    /// The name of the test.
    pub name: String,
    /// Whether the test is skipped and so does not count as coverage.
    pub skipped: bool,
}

/// A piece of code (or its documentation) that cites a requirement.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct CodeCitation {
    /// The requirement cited; not serialized, the report keys on it.
    #[serde(skip)]
    pub identifier: String,
    /// The file of the citation.
    pub path: String,
    /// The line of the citation.
    pub line: usize,
}

/// What a Rust or Actus scanner found in one file. Only requirement
/// identifiers are kept; bug identifiers are validated and dropped.
#[derive(Debug, Default)]
pub struct CitationScan {
    /// Tests and the requirements they cite.
    pub tests: Vec<TestCitation>,
    /// Code citations.
    pub code: Vec<CodeCitation>,
    /// Problems found while scanning.
    pub violations: Vec<Violation>,
}

impl CitationScan {
    /// Validates one token found at `path:line`. Returns it when it is a
    /// well-formed requirement identifier; reports it when it is malformed;
    /// returns `None` for a bug identifier, which is only format-checked.
    pub fn accept(&mut self, path: &str, line: usize, token: &str) -> Option<String> {
        match crate::identifiers::validate(token) {
            Ok(crate::identifiers::IdentifierKind::Requirement) => Some(token.to_owned()),
            Ok(crate::identifiers::IdentifierKind::Bug) => None,
            Err(message) => {
                self.violations.push(Violation::new(path, line, message));
                None
            }
        }
    }

    /// Records every identifier mentioned in `text` as a code citation.
    pub fn cite_in_code(&mut self, path: &str, line: usize, text: &str) {
        for (_, token) in crate::identifiers::candidates(text) {
            if let Some(identifier) = self.accept(path, line, token) {
                self.code.push(CodeCitation { identifier, path: path.to_owned(), line });
            }
        }
    }

    /// Reports every identifier mentioned in `text`, which is a plain comment
    /// of the language named by `comment`, where no citation is valid.
    pub fn reject_in_plain_comment(&mut self, path: &str, line: usize, text: &str, comment: &str) {
        for (_, token) in crate::identifiers::candidates(text) {
            let message = format!(
                "`{token}` in a {comment} is not a citation: cite it in the documentation form of the language"
            );
            self.violations.push(Violation::new(path, line, message));
        }
    }
}
