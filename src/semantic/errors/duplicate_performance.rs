//! The two places of one role performed twice for one type.

use crate::lexer::SourceSpan;

/// A role performed for a type by two performances (REQ-TYPE-0028, `E1156`).
///
/// A module that holds a copy of a performance of another module names that module; the program
/// itself, or the file being analysed, is `None`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DuplicatePerformance {
    pub role: String,
    pub target: String,
    pub first_module: Option<String>,
    pub second_module: Option<String>,
    /// Where the first performance is written, in the file of `first_module`.
    pub first_span: SourceSpan,
}
