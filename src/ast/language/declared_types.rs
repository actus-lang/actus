//! What makes a type one that the language declares. A program may declare a
//! type that has the same name, so the identity of the type decides.

use crate::ast::{
    BOXED_TYPE_NAME, DeclarationIdentity, Role, TypeName, is_builtin_enum_name,
    lookup_builtin_type, names_scalar_type, names_value_type, primitive_type,
};

/// Whether the language declares a type named `name` itself: a scalar, a
/// builtin type, one of its enums (`Option`, `Result`, `SerializationError`),
/// an arena, a region or the owner of a block. A program that declares a type
/// of such a name has another type, which is never taken for this one.
pub(crate) fn language_declares_type(name: &str) -> bool {
    matches!(name, "Arena" | "Region" | BOXED_TYPE_NAME)
        || is_builtin_enum_name(name)
        || lookup_builtin_type(name).is_some()
        || primitive_type(name).is_some()
}

/// REQ-CG-0049: the names that have a builtin identity. The registry resolves
/// a written name that no declaration of the program takes to the builtin
/// type of that name when this list has it, and to no declaration otherwise;
/// a builtin of any other name names no declaration
/// ([`DeclarationIdentity::names_a_declaration`]). The list is the types the
/// language declares and `Box`, which the language does not declare and which
/// has had a builtin identity since identities were introduced.
pub(crate) fn names_builtin_type(name: &str) -> bool {
    name == "Box" || language_declares_type(name)
}

/// The types of the language that a call may spell, applied to arguments, where
/// the name of a verb stands. Such a call has the type that its callee spells,
/// so an action that takes the call as an argument judges the call itself.
/// `Array[Int, 4]()` and `Arena[64]()` make a value this way. The other names
/// make none: a buffer is made by the literal `Buffer[8]` and a value of
/// `Option` or `Result` by a constructor. A call that spells one of them is
/// rejected, and because its type is known the fault reported is that of the
/// call or of the type it spells, not a type parameter that an action could
/// not infer from it.
/// REQ-CG-0049: every name here is one of [`names_builtin_type`].
pub(super) const CALLED_TYPE_NAMES: [&str; 7] =
    ["Array", "Arena", "Buffer", "Box", "Map", "Option", "Result"];

/// Whether `callee`, as a call spells what it calls, applies one of the
/// [`CALLED_TYPE_NAMES`] to arguments.
pub(crate) fn is_type_constructor_callee(callee: &str) -> bool {
    callee.split_once('[').is_some_and(|(name, _)| CALLED_TYPE_NAMES.contains(&name))
}

impl DeclarationIdentity {
    /// REQ-CG-0049: whether the identity names a declaration, so a type made
    /// of it has an identity. A name that was looked for and that no
    /// declaration has names none, and neither does a builtin of a name that
    /// [`names_builtin_type`] does not have: the language declares no such
    /// type, whoever made the identity.
    pub fn names_a_declaration(&self) -> bool {
        match self {
            Self::Unknown { .. } => false,
            Self::Builtin { name } => names_builtin_type(name),
            Self::Declaration(_) | Self::GenericParameter { .. } | Self::Const { .. } => true,
        }
    }

    /// The name that a program gave to what the identity names: the name of a declaration or
    /// of a type parameter. `None` for a type of the language, a constant and a name that no
    /// declaration has.
    /// REQ-TYPE-0053: a message asks here whether a declared type has the name of a type of the
    /// language, and names it by its identity when it does.
    pub(crate) fn declared_name(&self) -> Option<&str> {
        match self {
            Self::Declaration(path) => Some(path.name()),
            Self::GenericParameter { name, .. } => Some(name),
            Self::Builtin { .. } | Self::Const { .. } | Self::Unknown { .. } => None,
        }
    }
}

/// A generic enum that the language declares.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LanguageEnum {
    /// `Option[T]`
    Option,
    /// `Result[T, E]`
    Result,
}

impl TypeName {
    /// Whether the type itself, not a slot of it, is a type parameter.
    pub fn is_type_parameter(&self) -> bool {
        self.resolved_identity().is_some_and(DeclarationIdentity::is_type_parameter)
    }

    /// Whether the type is the type `name` of the language, not one that a
    /// program declares with that name.
    /// REQ-CG-0033
    pub fn is_language_type(&self, name: &str) -> bool {
        let package = self.resolved_identity().and_then(DeclarationIdentity::declared_package);
        self.name == name && package.is_none()
    }

    /// Whether the type is `Void`, the type of the language that holds nothing: a place of this
    /// type holds no participant, so no argument is written for a payload slot of it and no
    /// sub-pattern stands for one. What the name names decides, never its spelling: a type or
    /// a type parameter that a program declares is not the type of the language, whatever its
    /// name is.
    /// REQ-CG-0033, REQ-TYPE-0057, REQ-TYPE-0058
    pub fn holds_nothing(&self) -> bool {
        let declared = self.resolved_identity().and_then(DeclarationIdentity::declared_name);
        self.name == "Void" && declared.is_none()
    }

    /// Whether the type is the `Buffer` of the language. What the name names decides, never its
    /// spelling alone, as in [`TypeName::holds_nothing`].
    /// REQ-CG-0049
    pub(crate) fn is_buffer(&self) -> bool {
        let declared = self.resolved_identity().and_then(DeclarationIdentity::declared_name);
        self.name == "Buffer" && declared.is_none()
    }

    /// Whether the type is an owner that the language declares: a buffer, an arena, a region or a
    /// box. Its value holds what the runtime keeps for it, so it moves when an owner takes it, and
    /// one owner releases it. What the name names decides, as in [`TypeName::is_buffer`]. An
    /// array and an enum of the language own what their type arguments own.
    /// REQ-OWN-0137
    pub(crate) fn is_language_owner(&self) -> bool {
        let declared = self.resolved_identity().and_then(DeclarationIdentity::declared_name);
        (matches!(self.name.as_str(), "Buffer" | "Arena" | "Region") && declared.is_none())
            || self.boxed_contents().is_some()
    }

    /// Whether the type is a scalar of the language (ADR-0126): a number or a `Bool`.
    /// REQ-COPY-0017
    pub fn names_scalar(&self) -> bool {
        self.arguments.is_empty() && names_scalar_type(&self.name)
    }

    /// Whether the type is one of a value, which every role holds as its own: a scalar, or a
    /// `String`.
    /// REQ-COPY-0017, REQ-COPY-0034
    pub fn names_value(&self) -> bool {
        self.arguments.is_empty() && names_value_type(&self.name)
    }

    /// The type of a participant of this type that is only observed. A value is never observed.
    /// REQ-CG-0052, REQ-CG-0085
    pub fn observed(self) -> Self {
        let role = if self.names_value() { self.reference_role } else { Some(Role::Abs) };
        Self { reference_role: role, ..self }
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

    /// REQ-CG-0049: the type as the builtin type of its name, when nothing has
    /// said what its name names and [`names_builtin_type`] has the name. A
    /// type whose name is resolved keeps what it names, so a type that a
    /// program declares with the name of a type of the language stays the
    /// type of the program, and a name that the list does not have stays
    /// without an identity. The parts of the type are left as they are.
    pub(crate) fn or_builtin_by_name(self) -> Self {
        if self.resolved.is_some() || !names_builtin_type(&self.name) {
            return self;
        }
        Self::builtin(self.name, self.arguments, self.reference_role, self.span)
    }

    /// Whether the type, or a part of it, has one of the names that `is_one` tells.
    pub fn names_any(&self, is_one: &dyn Fn(&str) -> bool) -> bool {
        is_one(&self.name) || self.arguments.iter().any(|argument| argument.names_any(is_one))
    }
}
