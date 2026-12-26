//! REQ-MOD-0022: what the analysis of one unit says about the bodies it
//! defines. Declarations are named by identity (ADR-0108, ADR-0141), so the
//! facts of two units about one declaration meet, whatever each unit calls it.

use std::collections::BTreeSet;

use crate::ast::{DeclarationId, GenericParam, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::errors::SemanticError;

/// REQ-MOD-0022: the bodies a unit defines, the drop contracts it performs and
/// the parts of the types it knows.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UnitFacts {
    pub(crate) bodies: Vec<Body>,
    /// The drop contracts, in declaration order.
    pub(crate) contracts: Vec<DropContract>,
    pub(crate) types: Vec<TypeShape>,
    /// The structs and enums without type parameters, and where each is
    /// declared.
    pub(crate) declared: Vec<(TypeName, SourceSpan)>,
    /// The types that the unit writes or makes outside its generic verbs.
    pub(crate) held: Vec<TypeName>,
    /// The C functions that the unit declares and that may give a view.
    pub(crate) foreign: Vec<BodyId>,
}

/// Which body a fact is about.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum BodyId {
    Verb(DeclarationId),
    /// A verb the compiler generated, which has no identity and is called by
    /// its own unit alone.
    Generated(String),
    /// The method `method` that the type `target` performs for `role`, both by
    /// identity key.
    Performed {
        role: String,
        target: String,
        method: String,
    },
}

/// A verb or a performed method.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Body {
    pub(crate) id: BodyId,
    /// A performed method as a message names it; `None` for a verb, which a
    /// message names as its caller spells it.
    pub(crate) spelling: Option<String>,
    /// The contracts of the body that no call may return to on its way.
    pub(crate) path_contracts: Vec<PathContract>,
    /// The type parameters of a generic verb.
    pub(crate) parameters: Vec<GenericParam>,
    /// The places of the type parameters whose participant the body itself owns or lends with `ins`.
    pub(crate) owned: Vec<usize>,
    pub(crate) releases: Vec<Release>,
    /// The calls the body makes, in source order.
    pub(crate) calls: Vec<Call>,
    /// The types that a generic verb writes or makes.
    pub(crate) held: Vec<TypeName>,
    /// Whether what the body gives may be a view or hold one.
    pub(crate) gives_view: bool,
    pub(crate) foreign_view_checks: Vec<ForeignViewCheck>,
}

/// A place of a body where `error` is one when one of `calls` gives a foreign view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ForeignViewCheck {
    pub(crate) calls: BTreeSet<SourceSpan>,
    pub(crate) error: SemanticError,
}

/// A contract of a body that gives the calls it leads to a longest path (REQ-EFF-0006).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PathContract {
    Bounded,
    StackLimit,
    Realtime,
}

/// An owner that ends inside a body: its type, where the body creates or
/// receives it, and the binding that holds it, if a source binding does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Release {
    pub(crate) type_name: TypeName,
    pub(crate) span: SourceSpan,
    pub(crate) binding: Option<String>,
}

/// A call a body makes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Call {
    pub(crate) callee: Callee,
    /// The callee as the body spells it.
    pub(crate) spelling: String,
    /// The type arguments of a call of a generic verb.
    pub(crate) arguments: Vec<TypeName>,
    pub(crate) span: SourceSpan,
}

/// What a call reaches.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Callee {
    Body(BodyId),
    /// The method `method` of `role`, performed by the type `target`, which
    /// may be a type parameter of the body, or, for a `dynamic` receiver, by
    /// any type of the program.
    Method {
        role: String,
        method: String,
        target: Option<TypeName>,
    },
}

/// A drop contract: the identity key and the spelling of its type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DropContract {
    pub(crate) target: String,
    pub(crate) spelling: String,
    pub(crate) body: BodyId,
}

/// The parts a value of a declared type owns: the types of its owned fields or
/// of the payloads of its variants, which may name its type parameters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TypeShape {
    /// The declaration key of the type.
    pub(crate) declaration: String,
    pub(crate) parameters: Vec<GenericParam>,
    pub(crate) parts: Vec<TypeName>,
    pub(crate) storage: Storage,
}

/// How a value of a declared type is stored. A part that is a view is written
/// with its role.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Storage {
    Fields {
        parts: Vec<TypeName>,
        packed: bool,
        alignment: u32,
    },
    /// The payload of each variant.
    Variants(Vec<Vec<TypeName>>),
}

/// The key of the declaration that `type_name` names, without its arguments.
pub(crate) fn declaration_key(type_name: &TypeName) -> String {
    type_name
        .resolved
        .map_or_else(|| type_name.name.clone(), |identity| identity.canonical_key().to_owned())
}

/// REQ-CLEAN-0052, BUG-0223: the key under which the checks compare types: the
/// declaration each part names, by its canonical identity (ADR-0108, ADR-0141),
/// with its reference role and its arguments. Two spellings of one declaration
/// share a key, and two declarations that share a spelling do not.
pub(crate) fn identity_key(type_name: &TypeName) -> String {
    let role = match type_name.reference_role {
        None => "",
        Some(Role::Abs) => "abs ",
        Some(Role::Ins) => "ins ",
        Some(Role::Erg) => "erg ",
        Some(Role::Dat) => "dat ",
    };
    let head = declaration_key(type_name);
    if type_name.arguments.is_empty() {
        return format!("{role}{head}");
    }
    let arguments = type_name.arguments.iter().map(identity_key).collect::<Vec<_>>();
    format!("{role}{head}[{}]", arguments.join(","))
}
