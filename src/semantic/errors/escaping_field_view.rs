//! A view held in a field of a value that outlives the source of the view.

use crate::lexer::SourceSpan;

/// REQ-DIAG-0001 (`E1018`): a value whose field holds a view of `origin` leaves the scope that
/// ends `origin`, by a return, a store through an `ins` parameter or a store in a longer-lived
/// place.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EscapingFieldView {
    /// The binding the view is taken of, or `temporary value` for a value no binding holds.
    pub origin: String,
    /// The field path, inside the escaping value, of the view: `b`, `inner.b`, or the variant of
    /// an enum payload such as `Some`. Empty when the value is itself the view.
    pub field_path: String,
    /// Where `origin` is declared, or the temporary value itself.
    pub origin_span: SourceSpan,
    /// The end of the scope that ends `origin`: the last character of its block, or of the
    /// temporary value.
    pub scope_end: SourceSpan,
    /// The `ins` participant that keeps the value when the call ends, if one does.
    pub left_in: Option<String>,
}

/// The origin name of a value that no binding holds.
pub const TEMPORARY_ORIGIN: &str = "temporary value";

impl EscapingFieldView {
    /// Whether the view is of a value that no binding holds.
    pub fn is_temporary(&self) -> bool {
        self.origin == TEMPORARY_ORIGIN
    }
}
