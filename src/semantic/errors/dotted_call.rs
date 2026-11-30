//! How a call written `receiver.verb(...)` is written in the one form.

use crate::ast::Role;

/// The one form of a call that was written `receiver.verb(arguments)`
/// (REQ-OWN-0079, REQ-DIAG-0013): `verb(label: ROLE receiver, arguments)`.
///
/// The pass that reports the error works it out from the declarations, so the fix of the
/// error needs only the text of the call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DottedCallRewrite {
    /// The name of the receiver's parameter: `self` for a verb or a role
    /// method, `arena` for `place`, `buffer` for `raw_slice`.
    pub receiver_label: String,
    /// The role written before the receiver: the role the signature declares
    /// for it. `None` when the receiver is a fresh value, which needs no role
    /// (REQ-OWN-0078).
    pub role: Option<Role>,
    /// The names of the parameters after the receiver, which label the
    /// arguments that were written without a name.
    pub parameters: Vec<String>,
    /// Whether the one form means what the method spelling meant: the call
    /// resolves to exactly one verb or method, and the role written is the
    /// role the compiler executed for the receiver.
    pub safe: bool,
}
