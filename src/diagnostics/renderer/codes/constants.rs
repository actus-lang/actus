//! What the diagnostics of constants say.

use crate::semantic::{ConstantError, SemanticErrorKind};

pub(super) fn message(kind: &SemanticErrorKind) -> Option<String> {
    let message = match kind {
        SemanticErrorKind::DuplicateConstantName { name } => {
            format!("duplicate constant declaration `{name}`")
        }
        SemanticErrorKind::AssignToConstant { name } => format!(
            "cannot assign to constant `{name}`: constants are fixed at compile time; declare an `erg` binding for a value that changes"
        ),
        SemanticErrorKind::Constant(error) => constant_error_message(error),
        _ => return None,
    };
    Some(message)
}

fn constant_error_message(error: &ConstantError) -> String {
    match error {
        ConstantError::NameTaken { name } => {
            format!("binding `{name}` has the name of a constant that is visible here")
        }
        ConstantError::Cycle { name } => {
            format!("constant `{name}` participates in a cyclic initializer")
        }
        ConstantError::RuntimeDependency { name } => {
            format!("constant `{name}` must use a compile-time expression")
        }
        ConstantError::RemainderByZero => "constant remainder divisor is zero".to_owned(),
        ConstantError::ArithmeticOverflow { operator, ty } if operator == "/" => {
            format!("constant `/` overflows `{ty}`; the minimum value divided by `-1` does not fit")
        }
        ConstantError::ArithmeticOverflow { operator, ty } => format!(
            "constant `{operator}` overflows `{ty}`; use `{operator}%` to wrap or `{operator}|` to saturate"
        ),
        ConstantError::ShiftCountOutOfRange { count, width } => {
            format!("constant shift count `{count}` is outside the valid range `0..{width}`")
        }
    }
}
