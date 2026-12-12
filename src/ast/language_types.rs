//! What makes a type one that the language declares. A program may declare a
//! type that has the same name, so the identity of the type decides.

use super::{DeclarationIdentity, TypeName};

/// A generic enum that the language declares.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LanguageEnum {
    /// `Option[T]`
    Option,
    /// `Result[T, E]`
    Result,
}

impl TypeName {
    /// Whether the type is the type `name` of the language, not one that a
    /// program declares with that name.
    /// REQ-CG-0033
    pub fn is_language_type(&self, name: &str) -> bool {
        let package = self.resolved_identity().and_then(DeclarationIdentity::declared_package);
        self.name == name && package.is_none()
    }

    /// The generic enum of the language that the type applies.
    /// REQ-CG-0033
    pub fn language_enum(&self) -> Option<LanguageEnum> {
        match self.arguments.len() {
            1 if self.is_language_type("Option") => Some(LanguageEnum::Option),
            2 if self.is_language_type("Result") => Some(LanguageEnum::Result),
            _ => None,
        }
    }

    /// Whether the type, or a part of it, has one of the names that `is_one` tells.
    pub fn names_any(&self, is_one: &dyn Fn(&str) -> bool) -> bool {
        is_one(&self.name) || self.arguments.iter().any(|argument| argument.names_any(is_one))
    }
}
