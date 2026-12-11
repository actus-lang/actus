//! The tags of the variants of the enums that the language declares.
//!
//! This is the one place that says what the tag of `Option.None`, `Option.Some`,
//! `Result.Ok` and `Result.Err` is. Both back ends, the constructors, the patterns,
//! `?` and the releases read it here. The tags of a `Result` are in a file that
//! the runtime and the target support of a freestanding program compile too. An
//! enum that a program declares counts its variants in declaration order,
//! whatever their names are.

use crate::ast::LanguageEnum;

/// REQ-CG-0033: `None` is 0, so a value whose bytes are all zero is `None`, at any
/// depth and for any payload, as a null view is (`Option[abs T]`).
pub(crate) const OPTION_NONE: u32 = 0;
pub(crate) const OPTION_SOME: u32 = 1;
pub(crate) use crate::runtime::{RESULT_ERR, RESULT_OK};

/// The variants of an enum that the language declares, each with its tag.
pub(crate) const fn language_variants(language_enum: LanguageEnum) -> [(&'static str, u32); 2] {
    match language_enum {
        LanguageEnum::Option => [("None", OPTION_NONE), ("Some", OPTION_SOME)],
        LanguageEnum::Result => [("Ok", RESULT_OK), ("Err", RESULT_ERR)],
    }
}
