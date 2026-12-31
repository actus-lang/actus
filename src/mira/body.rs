//! The body of a callable: its participants and its blocks.

use crate::ast::{Role, TypeId};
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
    /// `ins` is lent one. A scalar that is not lent is a value and has no role (ADR-0126).
    pub role: Option<Role>,
    /// Where the participant is written, or the expression whose value a temporary holds.
    pub span: SourceSpan,
}

/// How a participant comes into a body. The name is the one that the program writes; a temporary
/// has none, so no reader ever sees a made name.
/// REQ-CG-0098, REQ-CG-0101
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LocalKind {
    /// The caller gives it. It holds its value where the body begins.
    Parameter { name: String },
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

    /// What the body gives to the caller; `None` for a verb without a result.
    pub fn result(&self) -> Option<LocalId> {
        self.locals.iter().position(|local| local.kind == LocalKind::Result).map(LocalId)
    }
}

impl LocalKind {
    /// Whether the caller gives or takes the value of the local, so that its storage is there from
    /// the first action of the body to the last.
    pub fn is_of_the_caller(&self) -> bool {
        matches!(self, Self::Parameter { .. } | Self::Result)
    }

    /// The name that the program writes, when it writes one.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Parameter { name } | Self::Binding { name } => Some(name),
            Self::Result | Self::Temporary => None,
        }
    }
}
