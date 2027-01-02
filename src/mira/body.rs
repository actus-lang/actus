//! The body of a callable: its participants and its blocks.

use crate::ast::{
    DeclarationIdentity, DispatchMode, HeldType, Holding, Role, TypeId, names_value_type,
};
use crate::lexer::SourceSpan;
use crate::semantic::CallableId;

use super::action::{Statement, Terminator};

/// A participant of one body, by its place in [`Body::locals`].
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LocalId(pub usize);

/// A block of one body, by its place in [`Body::blocks`].
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BlockId(pub usize);

/// What a verb, a performed method or an instance of a generic verb does: the actions, in the
/// order in which they happen, and the participants of them.
/// REQ-CG-0097
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Body {
    /// The callable whose body it is; a call that names it reaches this body (REQ-CG-0089).
    pub callable: CallableId,
    /// The name of the callable as the program writes it, for a reader.
    pub name: String,
    /// Where the callable is written. The span of every action lies in it.
    pub span: SourceSpan,
    /// The type parameters of the callable that only a number can be given for. A value of one is a
    /// scalar (REQ-COPY-0032).
    pub numeric_parameters: Vec<String>,
    pub locals: Vec<Local>,
    /// The first block is where the body begins.
    pub blocks: Vec<Block>,
}

/// Actions that happen one after another. The terminator says where control goes then, so a block
/// without one cannot be written.
/// REQ-CG-0100
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Block {
    pub statements: Vec<Statement>,
    pub terminator: Terminator,
}

/// A participant of the actions of a body.
/// REQ-CG-0098
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Local {
    pub kind: LocalKind,
    pub ty: TypeId,
    /// How the participant takes part: `erg` and `dat` own their value, `abs` observes one and
    /// `ins` is lent one. A value that is not lent has no role (ADR-0126), nor has what was read
    /// of an enum without payloads: it owns nothing, and nothing of it is released.
    /// REQ-CG-0071, REQ-CG-0116
    pub role: Option<Role>,
    /// Where the participant is written, or the expression whose value a temporary holds. For a
    /// temporary that holds the number of an element, it is the expression of the element.
    pub span: SourceSpan,
}

/// How a participant comes into a body. The name is the one that the program writes; a temporary
/// has none, so no reader ever sees a made name.
/// REQ-CG-0098, REQ-CG-0101
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalKind {
    /// The caller gives it. It holds its value where the body begins. A dynamic one is any type
    /// that performs a role, and has the role as its type.
    Parameter { name: String, dispatch: DispatchMode },
    /// What the body gives to the caller.
    Result,
    /// A binding that the program declares.
    Binding { name: String },
    /// It holds the value of an expression between two actions.
    Temporary,
}

impl Body {
    /// The block where the body begins.
    pub const ENTRY: BlockId = BlockId(0);

    pub fn local(&self, local: LocalId) -> Option<&Local> {
        self.locals.get(local.0)
    }

    pub fn block(&self, block: BlockId) -> Option<&Block> {
        self.blocks.get(block.0)
    }

    /// Whether the type `ty` is the type of a value in this body.
    /// REQ-CG-0098
    pub fn is_value(&self, ty: TypeId) -> bool {
        is_value(ty, &self.numeric_parameters)
    }

    /// What the body gives to the caller; `None` for a verb without a result.
    pub fn result(&self) -> Option<LocalId> {
        self.locals.iter().position(|local| local.kind == LocalKind::Result).map(LocalId)
    }
}

/// Whether the type `ty` is the type of a value, where only a number can be given for the type
/// parameters `numeric_parameters`: a scalar or a `String`, which takes part in no role (ADR-0126,
/// ADR-0156). So is a participant of the type `Void`, which only the instance of a generic verb
/// has: a value without bytes (ADR-0154).
/// REQ-CG-0098, REQ-COPY-0034, REQ-CG-0057
pub(super) fn is_value(ty: TypeId, numeric_parameters: &[String]) -> bool {
    match ty.declaration().identity() {
        DeclarationIdentity::Builtin { name } => name == "Void" || names_value_type(name),
        DeclarationIdentity::GenericParameter { name, .. } => numeric_parameters.contains(name),
        _ => false,
    }
}

impl Local {
    /// The type of the local and how its role holds the value.
    pub fn held(&self) -> HeldType {
        let holding = match self.role {
            Some(Role::Abs) => Holding::Observed,
            Some(Role::Ins) => Holding::Lent,
            Some(Role::Erg | Role::Dat) | None => Holding::Owned,
        };
        HeldType { ty: self.ty, holding }
    }
}

impl LocalKind {
    /// Whether the caller gives or takes the value of the local, so that its storage is there from
    /// the first action of the body to the last.
    pub fn is_of_the_caller(&self) -> bool {
        matches!(self, Self::Parameter { .. } | Self::Result)
    }

    /// Whether the participant is a dynamic object.
    /// REQ-CG-0107
    pub fn is_dynamic(&self) -> bool {
        matches!(self, Self::Parameter { dispatch: DispatchMode::Dynamic, .. })
    }

    /// The name that the program writes, when it writes one.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Parameter { name, .. } | Self::Binding { name } => Some(name),
            Self::Result | Self::Temporary => None,
        }
    }
}
