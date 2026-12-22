//! Which spellings name one type: the declaration that they resolve to, their arguments and the
//! role of a view tell, and neither the place nor the path that is written.

use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

use crate::ast::decl::{DeclarationId, Role, TypeName};

impl PartialEq for TypeName {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for TypeName {}

impl Hash for TypeName {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl PartialOrd for TypeName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TypeName {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

impl TypeName {
    /// What two spellings of one type have in common.
    fn key(&self) -> (TypeNameKey<'_>, &[TypeName], Option<&Role>) {
        let declared = match &self.resolved {
            Some(identity) => TypeNameKey::Resolved(identity),
            None => TypeNameKey::Unresolved(&self.name),
        };
        (declared, &self.arguments, self.reference_role.as_ref())
    }
}

#[derive(Eq, Hash, Ord, PartialEq, PartialOrd)]
enum TypeNameKey<'a> {
    Resolved(&'a DeclarationId),
    Unresolved(&'a str),
}
