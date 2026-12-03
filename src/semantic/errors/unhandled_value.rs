//! The two values that carry an outcome the caller has to look at (REQ-TYPE-0018).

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
}

impl UnhandledValue {
    /// The text of the diagnostic: the producer when there is one, then the built-in reason.
    pub fn message(&self) -> String {
        let name = self.carrier.name();
        let reason = self.carrier.reason();
        match &self.callee {
            Some(callee) => format!("must-use `{name}` from `{callee}` was ignored: {reason}"),
            None => format!("must-use `{name}` was ignored: {reason}"),
        }
    }
}
