//! How an unlabelled console call is written in the labelled form.

/// The labelled form of an unlabelled console call (E1021, REQ-STD-0017): the call
/// is written `callee(label: x)` with the argument it has today.
///
/// The analyzer works it out from the call it resolved, so the fix of the error
/// needs only the text of the call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConsoleFormRewrite {
    /// The console intrinsic that replaces the call: `print`, `println`,
    /// `eprint` or `eprintln`.
    pub callee: &'static str,
    /// The label of the value in the labelled form; `None` when the analysed
    /// type names no label and a person chooses it.
    pub label: Option<&'static str>,
    /// Whether the labelled form is certain: the analysed type names a label.
    pub safe: bool,
}
