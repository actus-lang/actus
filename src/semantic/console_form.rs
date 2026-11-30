//! The console calls that the one console API replaces (ADR-0084, REQ-STD-0005,
//! REQ-STD-0006): every call whose output changes when `print` and `eprint`
//! stop writing a newline, and every call of a standard library console verb
//! that the same change removes, is reported with `E1154` and the call that
//! replaces it.

use crate::ast::{Argument, IntrinsicKind, lookup_call_intrinsic};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{ConsoleFormRewrite, SemanticError, SemanticErrorKind};

/// The labels whose `print` and `eprint` output gets a newline today.
const NEWLINE_LABELS: [&str; 5] = ["string", "int", "byte", "bool", "format"];

/// A console verb of the standard library `io` module, and the console
/// intrinsic and label that replace it: `(verb, intrinsic, label)`.
const STD_CONSOLE_VERBS: [(&str, &str, &str); 7] = [
    ("println", "println", "string"),
    ("print_int", "println", "int"),
    ("printlnb", "println", "buffer"),
    ("eprintln", "eprintln", "buffer"),
    ("eprint_int", "eprintln", "int"),
    ("printb", "print", "buffer"),
    ("eprint", "eprint", "buffer"),
];

impl Analyzer {
    /// REQ-STD-0005, REQ-STD-0006: reports the console call that the one console API
    /// replaces. It runs after the call itself was analysed, so a call with
    /// another error reports that error first.
    pub(super) fn reject_changed_console_form(
        &self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let rewrite = if self.is_built_in_console_call(callee, arguments) {
            Self::intrinsic_console_rewrite(callee, arguments)
        } else {
            self.std_console_rewrite(callee)
        };
        match rewrite {
            Some(rewrite) => Err(SemanticError {
                kind: SemanticErrorKind::ConsoleFormChanged { written: callee.to_owned(), rewrite },
                span,
            }),
            None => Ok(()),
        }
    }

    /// REQ-STD-0005: `print` and `eprint` with a label that writes a newline today
    /// become `println` and `eprintln`, which write it for good; REQ-STD-0008: the
    /// `buffer` label does not change and is not reported.
    fn intrinsic_console_rewrite(
        callee: &str,
        arguments: &[Argument],
    ) -> Option<ConsoleFormRewrite> {
        let intrinsic = match lookup_call_intrinsic(callee)? {
            IntrinsicKind::Print => "println",
            IntrinsicKind::Eprint => "eprintln",
            _ => return None,
        };
        let label = arguments.first()?.name.as_deref()?;
        (NEWLINE_LABELS.contains(&label)).then_some(ConsoleFormRewrite {
            callee: intrinsic,
            label: None,
            safe: true,
        })
    }

    /// REQ-STD-0006: a call of one of the `io` console verbs becomes the console
    /// intrinsic. The call is safe to rewrite when it is a statement that drops
    /// its `Result`, because the intrinsic has no value.
    fn std_console_rewrite(&self, callee: &str) -> Option<ConsoleFormRewrite> {
        if matches!(callee, "eprint" | "eprintln") {
            // Written without a path, the call already has the text of its new form.
            return None;
        }
        let name = self.call_signature_name(callee)?;
        let identity = self.signatures.get(&name)?.identity?;
        let (package, module_path, verb_name) = identity.declaration_parts()?;
        if !is_std_io_module(package, module_path) {
            return None;
        }
        let (_, intrinsic, label) =
            STD_CONSOLE_VERBS.iter().find(|(verb, _, _)| *verb == verb_name)?;
        Some(ConsoleFormRewrite {
            callee: intrinsic,
            label: Some(label),
            safe: self.call_value_dropped,
        })
    }
}

/// Whether a declaration of `package` and `module_path` is in the standard
/// library `io` module: `std::io` of the `std` package, `io` of the `std`
/// package when the standard library is checked itself, or the module that
/// `import { open io }` binds from the standard library of a single file.
fn is_std_io_module(package: &str, module_path: &str) -> bool {
    matches!((package, module_path), ("std", "std::io" | "io") | ("io", "io"))
}
