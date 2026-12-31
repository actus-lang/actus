//! What makes a type the standard owner `Boxed[T]` (ADR-0147).

use crate::ast::{DeclarationIdentity, TypeName};

/// The name of the owner of a block, which the compiler declares.
pub const BOXED_TYPE_NAME: &str = "Boxed";

impl TypeName {
    /// REQ-STD-0018: the type of the contents when this type is the standard
    /// owner `Boxed[T]`. The type is found by its identity, so a type of the
    /// program that has the same name is never taken for it.
    pub fn boxed_contents(&self) -> Option<&TypeName> {
        let Some(DeclarationIdentity::Builtin { name }) = self.resolved_identity() else {
            return None;
        };
        match self.arguments.as_slice() {
            [contents] if name == BOXED_TYPE_NAME => Some(contents),
            _ => None,
        }
    }
}
