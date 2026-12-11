//! Scalar view errors: an `abs` role written on a scalar type where a type
//! argument or an enum payload is expected (ADR-0046 2.3, ADR-0126, `E1147`).

/// Semantic errors raised when `abs` is applied to a scalar type. A scalar is a
/// value and has no view, so the `abs` form is rejected instead of being
/// passed by value where the payload is a pointer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScalarViewTypeError {
    /// A scalar that a dynamic object is to stand for.
    DynamicObject { type_name: String },
    /// `abs <scalar>` written as a type argument or an enum payload type.
    Argument { type_name: String },
    /// A generic declaration holds `abs <parameter>` and the instantiation
    /// binds the parameter to a scalar.
    Instantiation { declaration: String, parameter: String, type_name: String },
}
