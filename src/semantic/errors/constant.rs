//! Constant-evaluation errors: a constant that depends on itself or on a
//! runtime value, and a constant expression that divides by zero, overflows
//! its type or shifts out of range (ADR-0115).

/// Semantic errors raised while a constant declaration or a constant
/// expression on integer literals is evaluated.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConstantError {
    Cycle {
        name: String,
    },
    RuntimeDependency {
        name: String,
    },
    /// A binding takes the name of a constant, or of a constant parameter (REQ-MOD-0030).
    NameTaken {
        name: String,
    },
    RemainderByZero,
    /// A trapping arithmetic operation on integer literals overflows its type
    /// (ADR-0115).
    ArithmeticOverflow {
        operator: String,
        ty: String,
    },
    ShiftCountOutOfRange {
        count: String,
        width: u16,
    },
}
