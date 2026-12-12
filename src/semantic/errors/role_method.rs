//! Role-method contract errors: a method that implements a role but whose
//! signature, effects, capabilities, realtime, determinism or `must_use`
//! contract differs from the role's declaration, and a role's declaration of a
//! method whose receiver names a type instead of `Self`.

/// Semantic errors raised when a role method does not match the contract that
/// its role declares.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RoleMethodError {
    /// REQ-CLEAN-0094 (`E1169`): a drop contract for a type that the language declares.
    LanguageDropContract {
        type_name: String,
    },
    Mismatch {
        role: String,
        method: String,
    },
    /// REQ-TYPE-0032 (`E1059`): the receiver of a performed method is written with another type
    /// than `target`, the one that the `perform` is for; `found` is the type written.
    PerformedReceiver {
        role: String,
        method: String,
        target: String,
        found: String,
    },
    EffectMismatch {
        role: String,
        method: String,
        expected: Vec<crate::ast::Effect>,
        found: Vec<crate::ast::Effect>,
    },
    CapabilityMismatch {
        role: String,
        method: String,
        expected: Vec<crate::ast::Capability>,
        found: Vec<crate::ast::Capability>,
    },
    RealtimeMismatch {
        role: String,
        method: String,
    },
    DeterministicMismatch {
        role: String,
        method: String,
    },
    MustUseMismatch {
        role: String,
        method: String,
        expected: Option<String>,
        found: Option<String>,
    },
    /// REQ-TYPE-0032 (`E1163`): the receiver of a role declaration is written with a type, not
    /// `Self`; `found` is the type written.
    ConcreteReceiver {
        role: String,
        method: String,
        found: String,
    },
}
