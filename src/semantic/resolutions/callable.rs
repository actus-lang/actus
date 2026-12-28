//! The identity of a body, which is the identity of the callee that reaches it.

use crate::ast::{DeclarationId, HeldType, PerformDecl, RoleId, TypeId, TypeName, VerbInstance};

/// REQ-CG-0089: a body, and the callee that reaches it. The identity holds no spelling: two units
/// that name one body in two ways give it one identity.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum CallableId {
    /// A verb of this or another module, a C function, or the instance of a generic verb, which
    /// is that verb with its type arguments.
    Verb { verb: DeclarationId, type_arguments: Vec<HeldType> },
    /// The method that `target` performs. The drop contract of a type is one.
    Performed { method: MethodId, target: TypeId },
}

/// A method of a role, or one that a `perform` of the role adds.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MethodId {
    pub role: RoleId,
    pub name: String,
}

impl CallableId {
    /// REQ-CG-0089: the verb that is declared as `identity`, or the instance of it that `instance`
    /// describes. `None` when no declaration was found for the verb or for a type argument.
    pub fn of_verb(
        identity: Option<DeclarationId>,
        instance: Option<&VerbInstance>,
    ) -> Option<Self> {
        let given = instance.map_or(&[][..], |instance| &instance.type_arguments);
        let type_arguments = given.iter().map(HeldType::of).collect::<Result<_, _>>().ok()?;
        Some(Self::Verb { verb: identity?, type_arguments })
    }

    /// REQ-CG-0089: the method `name` that `perform` performs for its type, which is `target`.
    /// `None` when no declaration was found for the role.
    pub(in crate::semantic) fn performed(
        perform: &PerformDecl,
        name: &str,
        target: TypeId,
    ) -> Option<Self> {
        Some(Self::Performed {
            method: MethodId { role: perform.role?, name: name.to_owned() },
            target,
        })
    }
}

impl CallableId {
    /// REQ-CG-0089: the method `name` of `perform`. `None` when no declaration was found for the role
    /// or for the type that performs it.
    pub(crate) fn of_method(perform: &PerformDecl, name: &str) -> Option<Self> {
        Self::performed(perform, name, performer_of(&perform.target)?)
    }
}

/// The type of the participant that `performer` names, however it is held.
pub(in crate::semantic) fn performer_of(performer: &TypeName) -> Option<TypeId> {
    HeldType::of(performer).ok().map(|held| held.ty)
}
