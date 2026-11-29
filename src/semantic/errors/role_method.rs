//! Role-method contract errors: a method that implements a role but whose
//! signature, effects, capabilities, realtime, determinism or `must_use`
//! contract differs from the role's declaration.

/// Semantic errors raised when a role method does not match the contract that
/// its role declares.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RoleMethodError {
    Mismatch {
        role: String,
        method: String,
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
}
