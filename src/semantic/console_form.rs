//! The console calls of the standard library verbs that the one console API removed (ADR-0084,
//! REQ-STD-0011, REQ-STD-0012): a call of `io::print`, `io::println`, `io::print_int`,
//! `io::printb`, `io::printlnb`, `io::eprint`, `io::eprintln`, `io::eprint_int` or `io::flush` is
//! reported with `E1154` and the console call that replaces it, because the verb it names is no
//! longer declared.

use crate::ast::Argument;
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{ConsoleFormRewrite, SemanticError, SemanticErrorKind};

/// A console verb that `std::io` declared before the one console API, with the console call and
/// label that replace it: `(verb, intrinsic, label)`. `flush` has no value and so no label.
const REMOVED_STD_CONSOLE_VERBS: [(&str, &str, Option<&str>); 9] = [
    ("print", "print", Some("string")),
    ("println", "println", Some("string")),
    ("print_int", "println", Some("int")),
    ("printlnb", "println", Some("buffer")),
    ("eprintln", "eprintln", Some("buffer")),
    ("eprint_int", "eprintln", Some("int")),
    ("printb", "print", Some("buffer")),
    ("eprint", "eprint", Some("buffer")),
    ("flush", "flush", None),
];

impl Analyzer {
    /// REQ-STD-0016, REQ-STD-0017: reports the unlabelled call `print(x)` or `eprint(x)` with
    /// `E1154`, and `println(x)` or `eprintln(x)` with `E1021`, whose output the
    /// one console API gives the label of the type of `x` and, for `print` and `eprint`, no
    /// newline. The fix writes `println(LABEL: x)` or `eprintln(LABEL: x)`, which writes the
    /// bytes the call wrote (`print(buffer: x)` for a buffer, which never ended the line); it is `safe` when the type names a label and `review` when it does
    /// not, because a person must then choose the label. Other calls are not reported.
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
            ("print", _) => "println",
            ("eprint", _) => "eprintln",
            ("println", _) => "println",
            ("eprintln", _) => "eprintln",
            _ => return Ok(()),
        };
        if matches!(callee, "println" | "eprintln") {
            // `println(x)` has no meaning of its own: it is an invalid argument.
            return Err(SemanticError {
                kind: SemanticErrorKind::UnlabelledConsoleValue {
                    callee: callee.to_owned(),
                    rewrite: ConsoleFormRewrite { callee: intrinsic, label, safe: label.is_some() },
                },
                span,
            });
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ConsoleFormChanged {
                written: callee.to_owned(),
                rewrite: ConsoleFormRewrite { callee: intrinsic, label, safe: label.is_some() },
            },
            span,
        })
    }

    /// REQ-STD-0016: the label that names the analysed type of the value of an unlabelled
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

    /// REQ-STD-0011, REQ-STD-0012: reports a call of a removed `std::io` console verb with the
    /// console call that replaces it. The arguments are analysed first, so a call with another
    /// error reports that error first.
    pub(super) fn reject_removed_console_verb(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(rewrite) = self.removed_console_rewrite(callee, arguments) else { return Ok(()) };
        for argument in arguments {
            self.visit_expression(&argument.expression)?;
        }
        Err(SemanticError {
            kind: SemanticErrorKind::ConsoleFormChanged { written: callee.to_owned(), rewrite },
            span,
        })
    }

    /// REQ-STD-0011: the rewrite of a call that names a removed console verb of the `std::io`
    /// module, or `None` when the call is not one. A name is recognized by the module it is
    /// written through and not by how `io` was imported: `io::println`, an alias of the module,
    /// and a bare name while a module named `io` is imported all count. A verb of the program
    /// with such a name, in a module of its own, keeps the call.
    ///
    /// REQ-STD-0012: the call is safe to rewrite when it is a statement that drops its `Result`,
    /// because the console call has no value.
    fn removed_console_rewrite(
        &self,
        callee: &str,
        arguments: &[Argument],
    ) -> Option<ConsoleFormRewrite> {
        let (namespace, verb) = match callee.rsplit_once("::") {
            Some((namespace, verb)) => (Some(namespace), verb),
            None => (None, callee),
        };
        let (_, intrinsic, label) =
            REMOVED_STD_CONSOLE_VERBS.iter().find(|(removed, _, _)| *removed == verb)?;
        let io_module = match namespace {
            Some(namespace) => self.imported_namespaces.get(namespace).filter(|p| is_io_path(p))?,
            None => self.imported_namespaces.values().find(|path| is_io_path(path))?,
        };
        let spelled_in_a_module = namespace.is_some();
        // A bare `flush()` and a bare console call with a built-in label are the new forms.
        if !spelled_in_a_module
            && (verb == "flush" || self.is_built_in_console_call(callee, arguments))
        {
            return None;
        }
        let module_name = io_module.rsplit("::").next().unwrap_or(io_module);
        if self.signatures.contains_key(callee)
            || self.signatures.contains_key(&format!("{module_name}::{verb}"))
        {
            return None;
        }
        Some(ConsoleFormRewrite { callee: intrinsic, label: *label, safe: self.call_value_dropped })
    }
}

/// Whether an import path names the standard library `io` module: `std::io`, or `io` for the
/// module that `import { open io }` binds in a single file or in the standard library itself.
fn is_io_path(path: &str) -> bool {
    path == "io" || path.ends_with("::io")
}
