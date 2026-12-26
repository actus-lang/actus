//! The unlabelled console call (ADR-0084, REQ-STD-0017): `print(x)`, `eprint(x)`, `println(x)` and
//! `eprintln(x)` are rejected with `E1021` and the labelled call that replaces them.

use crate::ast::{HeldType, PrimitiveType, primitive_type};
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
        let label = self.type_of(value).and_then(console_label);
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
}

/// The label that names a value of the type `held` in a console call: `string`, `int`, `buffer` or
/// `bool`. `int` names a number of every integer type of up to 64 bits, which is what the console
/// writes; the console writes a value of no other type.
/// REQ-STD-0017, REQ-TYPE-0086
pub(super) fn console_label(held: HeldType) -> Option<&'static str> {
    match held.language_name()? {
        "String" => Some("string"),
        "Buffer" => Some("buffer"),
        "Bool" => Some("bool"),
        "Int" => Some("int"),
        name => match primitive_type(name)? {
            PrimitiveType::Integer { width, .. } if width <= 64 => Some("int"),
            _ => None,
        },
    }
}
