//! The resolution of a dotted call that is not a constructor (ADR-0136,
//! REQ-TYPE-0016): `target.name(arguments)` where the target is a value is
//! the method spelling, which does not call a verb (ADR-0134). It is reported
//! with `E1152` and its fix before the analysis starts, so the analysis
//! receives constructors, calls and field accesses, never a dotted call.
//!
//! The pass reads the syntax and the declarations of the program only; it
//! holds no analysis state and reads no type. The facts that the fix needs
//! are the declared role of `self` in every verb or method of that name, how
//! many there are, and the role written at the declaration of the receiver's
//! binding in the enclosing verb. Where those facts do not settle the fix, it
//! is `review` or absent.

mod bindings;
mod declarations;
mod receiver_target;
mod rewrite;
mod scan;

pub(crate) use scan::{dotted_call_reached_analysis, report_dotted_calls};
