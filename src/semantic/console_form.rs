//! The unlabelled console call (ADR-0084, REQ-STD-0017): `print(x)`, `eprint(x)`, `println(x)` and
//! `eprintln(x)` are rejected with `E1021` and the labelled call that replaces them.

use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{ConsoleFormRewrite, SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-STD-0017: reports the unlabelled call `print(x)`, `eprint(x)`, `println(x)` or
    /// `eprintln(x)` with `E1021`, because the one console API names the kind of the value with a
    /// label. The fix writes `println(LABEL: x)` or `eprintln(LABEL: x)` with the label of the
    /// analysed type of `x`, and `print(buffer: x)` or `eprint(buffer: x)` for a buffer, which an
    /// unlabelled `print` never ended with a newline. It is `safe` when the type names a label and
    /// `review` when it does not, because a person must then choose the label. Other calls are
    /// not reported.
    pub(super) fn reject_unlabelled_print(
        &self,
        callee: &str,
        value: &crate::ast::Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let label = self.unlabelled_print_label(value);
        // A buffer was written without a newline, and still is: `print(buffer:)` keeps its bytes.
        let intrinsic = match (callee, label) {
            ("print", Some("buffer")) => "print",
            ("eprint", Some("buffer")) => "eprint",
            ("print" | "println", _) => "println",
            ("eprint" | "eprintln", _) => "eprintln",
            _ => return Ok(()),
        };
        Err(SemanticError {
            kind: SemanticErrorKind::UnlabelledConsoleValue {
                callee: callee.to_owned(),
                rewrite: ConsoleFormRewrite { callee: intrinsic, label, safe: label.is_some() },
            },
            span,
        })
    }

    /// REQ-STD-0017: the label that names the analysed type of the value of an unlabelled
    /// console call: `string`, `int`, `buffer` or `bool`. The unlabelled form accepts no other
    /// type; `None` leaves the choice of a label to a person.
    fn unlabelled_print_label(&self, value: &crate::ast::Expr) -> Option<&'static str> {
        use crate::ast::BuiltinType;
        match self.expression_type(value)? {
            BuiltinType::String => Some("string"),
            BuiltinType::Buffer => Some("buffer"),
            BuiltinType::Bool => Some("bool"),
            BuiltinType::Int => Some("int"),
            _ => None,
        }
    }
}
