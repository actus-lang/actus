//! Realtime errors: a call, a loop, a floating-point operation or a recursion
//! in a verb that must meet a realtime budget.

/// Semantic errors raised when a `realtime` verb breaks a realtime guarantee.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RealtimeError {
    Effect { callee: String, effect: crate::ast::Effect },
    UnboundedLoop,
    FloatingPoint,
    UnboundedRecursion,
}
