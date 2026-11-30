//! How a console call that the one console API replaces is written in the new form.

/// The new form of a console call (E1154, REQ-STD-0011, REQ-STD-0012): the call
/// is written `callee(label: ...)` with the arguments it has today.
///
/// The analyzer works it out from the call it resolved, so the fix of the error
/// needs only the text of the call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConsoleFormRewrite {
    /// The console intrinsic that replaces the call: `print`, `println`,
    /// `eprint`, `eprintln` or `flush`.
    pub callee: &'static str,
    /// The label of the value in the new form (a removed standard library verb
    /// named its value `text` or `value`); `None` for `flush()`, which has no value.
    pub label: Option<&'static str>,
    /// Whether the new form means what the call meant: the call is a statement
    /// that drops its value. The new form has no value, so a call whose
    /// `Result` is used needs a person to decide what replaces it.
    pub safe: bool,
}
