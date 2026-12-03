//! The two values that carry an outcome the caller has to look at (REQ-TYPE-0018,
//! REQ-TYPE-0023).

use crate::lexer::SourceSpan;

/// A value that is implicitly must-use: a `Result` carries an error and an `Option` may hold no
/// value. A statement that discards one is rejected with `E1120`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnhandledCarrier {
    /// A `Result[T, E]`.
    Result,
    /// An `Option[T]`.
    Option,
}

impl UnhandledCarrier {
    /// The type constructor as it is written: `Result` or `Option`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Result => "Result",
            Self::Option => "Option",
        }
    }

    /// The built-in reason that the diagnostic gives, in the place of the reason that a
    /// `meta must_use` declaration states.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Result => "a `Result` carries an error that must be handled",
            Self::Option => "an `Option` may hold no value, which must be handled",
        }
    }
}

/// A `Result` or an `Option` that an expression statement discards (REQ-TYPE-0018).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnhandledValue {
    /// Which of the two the discarded value is.
    pub carrier: UnhandledCarrier,
    /// The verb that produced the value when the expression is a call.
    pub callee: Option<String>,
    /// Whether `?` can propagate the value from the enclosing verb (REQ-TYPE-0021).
    pub try_compatible: bool,
    /// Set when the value is held by a binding that nothing uses (REQ-TYPE-0023) instead of
    /// being an expression statement of its own.
    pub unused_binding: Option<UnusedBinding>,
}

/// The declaration `erg name = initializer;` of a binding that holds a `Result` or an `Option`
/// and is never used in its scope (REQ-TYPE-0023). The error spans the whole declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnusedBinding {
    /// The name of the binding.
    pub name: String,
    /// The initializer expression of the declaration.
    pub initializer: SourceSpan,
    /// Whether the initializer is a fresh value (a call or a constructor with a payload), which
    /// `drop(...)` accepts as its operand (REQ-TYPE-0020).
    pub initializer_is_fresh: bool,
}

impl UnhandledValue {
    /// The text of the diagnostic: the producer when there is one, then the built-in reason.
    pub fn message(&self) -> String {
        let name = self.carrier.name();
        let reason = self.carrier.reason();
        if let Some(binding) = &self.unused_binding {
            let binding = &binding.name;
            return match &self.callee {
                Some(callee) => format!(
                    "binding `{binding}` holds a must-use `{name}` from `{callee}` and is never used: {reason}"
                ),
                None => format!(
                    "binding `{binding}` holds a must-use `{name}` and is never used: {reason}"
                ),
            };
        }
        match &self.callee {
            Some(callee) => format!("must-use `{name}` from `{callee}` was ignored: {reason}"),
            None => format!("must-use `{name}` was ignored: {reason}"),
        }
    }
}
