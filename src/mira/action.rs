//! What a body does: statements, after which control goes on, and terminators, which say where it
//! goes.

use crate::ast::{BinaryOp, DeclarationId, DispatchMode, HeldType, Role, TypeId, UnaryOp};
use crate::lexer::SourceSpan;
use crate::semantic::Callee;

use super::body::{BlockId, LocalId};
use super::place::Place;

/// Which construct of the source an action comes from.
/// REQ-CG-0101
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Source {
    pub span: SourceSpan,
    pub origin: Origin,
}

/// Why the action is there. A construct that means several actions gives each of them its span.
/// REQ-CG-0101
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    /// The source writes the action.
    Written,
    /// The `?` at the span takes the value out or leaves the verb.
    Try(SourceSpan),
    /// The `if`, the `case`, the `&&` or the `||` at the span chooses.
    Conditional(SourceSpan),
    /// The loop at the span counts, or begins its next turn.
    Loop(SourceSpan),
    /// The scope at the span ends.
    ScopeEnd(SourceSpan),
}

/// An action after which control goes on to the next one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Statement {
    pub kind: StatementKind,
    pub source: Source,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StatementKind {
    /// Makes `value` and puts it at `target`, which holds no value that needs an end.
    Assign { target: Place, value: Rvalue },
    /// The storage of a local begins; it holds no value yet.
    StorageLive(LocalId),
    /// The storage of a local ends; it holds no value that needs an end.
    StorageDead(LocalId),
    /// Ends the owner at the place: its drop contract runs, and what it owns is released.
    /// REQ-CG-0112
    End(Place),
    /// Frees the block of the box at the place. What the box held has ended or has left it.
    /// REQ-CG-0115
    Free(Place),
}

/// A participant or a value of an action, and how it takes part in it.
/// REQ-CG-0099
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Operand {
    Constant(Constant),
    /// The value at the place is read: a scalar, a `String`, or the variant of an enum without a
    /// payload. It stays where it is (ADR-0126, REQ-CG-0116).
    Read(Place),
    /// The value at the place is handed over: the place holds none afterwards.
    HandedOver(Place),
    /// The value at the place is observed and stays unchanged.
    Observed(Place),
    /// The value at the place is lent for the action and comes back.
    Lent(Place),
}

/// A value that the program writes, or that a declaration of a constant gives.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Constant {
    /// An integer of the type `ty`: its number without the sign, and the sign.
    Integer {
        magnitude: u128,
        negative: bool,
        ty: TypeId,
    },
    /// A float of the type `ty`, by the bits of its value as an `f64`.
    Float {
        bits: u64,
        ty: TypeId,
    },
    Bool {
        value: bool,
        ty: TypeId,
    },
    String {
        value: String,
        ty: TypeId,
    },
    /// The constant that `constant` declares.
    Declared {
        constant: DeclarationId,
        ty: TypeId,
    },
    /// The number that a caller gives for the type parameter `name`.
    Parameter {
        name: String,
        ty: TypeId,
    },
    /// The value without bytes, of the type `Void` (REQ-CG-0057).
    Nothing {
        ty: TypeId,
    },
}

/// The value that an assignment makes. An operator that has no number for its operands stops the
/// program: it is one action, and no other one happens after it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Rvalue {
    /// The operand itself.
    Use(Operand),
    Unary {
        operator: UnaryOp,
        operand: Operand,
    },
    /// Both operands are ready before it. `&&` and `||` evaluate the second one on one path only
    /// and are no operators of a body.
    Binary {
        operator: BinaryOp,
        left: Operand,
        right: Operand,
    },
    /// The scalar as a value of the type `target`.
    Cast {
        operand: Operand,
        target: TypeId,
    },
    /// A struct or a pack of the type `ty`, with a value for each field that is named.
    Struct {
        ty: TypeId,
        fields: Vec<(String, Operand)>,
    },
    /// The variant `variant` of the enum `ty`, by its place in the declaration, with a value for
    /// each payload slot.
    Variant {
        ty: TypeId,
        variant: usize,
        slots: Vec<(usize, Operand)>,
    },
    /// A buffer of `length` bytes.
    Buffer {
        length: Operand,
        ty: TypeId,
    },
}

/// The last action of a block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Terminator {
    pub kind: TerminatorKind,
    pub source: Source,
}

/// Where control goes. A block has exactly one.
/// REQ-CG-0100
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TerminatorKind {
    Goto(BlockId),
    /// Goes on in `then` when the `Bool` holds, and in `otherwise` when it does not.
    SwitchBool {
        condition: Operand,
        then: BlockId,
        otherwise: BlockId,
    },
    /// Goes on in the block of the variant that the enum at `subject` holds, and in `otherwise`
    /// for a variant without an arm.
    SwitchTag {
        subject: Place,
        arms: Vec<TagArm>,
        otherwise: Option<BlockId>,
    },
    /// Performs `callee` with its participants, puts what it gives at `result` and goes on in
    /// `next`.
    Call {
        callee: Callee,
        arguments: Vec<Argument>,
        result: Option<Place>,
        next: BlockId,
    },
    /// Builds `value`, of the type `contents`, in a block of its own. Either it happens: the parts
    /// are handed over, `result` holds `Ok` with the box, and control goes on in `built`. Or there
    /// is no block: no part is handed over, `result` holds `Err`, and control goes on in `refused`.
    /// REQ-STD-0019, REQ-STD-0022
    Box {
        contents: HeldType,
        value: BuiltValue,
        result: Place,
        built: BlockId,
        refused: BlockId,
    },
    /// Gives the result to the caller. Every owner of the body has ended or was handed over.
    Return,
}

/// A value that is built where it stays: each of its parts goes to its own place there, and the
/// whole value is nowhere before.
/// REQ-STD-0019
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BuiltValue {
    /// A part that is ready.
    Part(Operand),
    /// A struct of the type `ty`, with a value for each field that is named.
    Struct { ty: TypeId, fields: Vec<(String, BuiltValue)> },
    /// The variant `variant` of the enum `ty`, with a value for each payload slot.
    Variant { ty: TypeId, variant: usize, slots: Vec<(usize, BuiltValue)> },
    /// An array of the type `ty`, whose bytes are all zero.
    Zeroes { ty: TypeId },
}

/// The block that a `switch` goes on in for one variant of an enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TagArm {
    /// The place of the variant in the declaration of the enum.
    pub variant: usize,
    pub block: BlockId,
}

/// A participant of a call, for the parameter at the same place in the declaration of the callee.
/// REQ-CG-0099
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Argument {
    pub operand: Operand,
    pub parameter: Parameter,
}

/// What a callee declares for one of its participants.
/// REQ-CG-0107
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Parameter {
    /// A value that is not lent has none.
    pub role: Option<Role>,
    /// The type, with the type arguments of the call. A dynamic participant has the role that it
    /// is declared with as its type.
    pub ty: TypeId,
    /// Whether the participant acts by the methods that its own type performs.
    pub dispatch: DispatchMode,
}

impl Constant {
    /// The value without bytes.
    /// REQ-CG-0057
    pub fn nothing() -> Self {
        Self::Nothing { ty: HeldType::owned_void().ty }
    }

    pub fn ty(&self) -> TypeId {
        match self {
            Self::Integer { ty, .. }
            | Self::Float { ty, .. }
            | Self::Bool { ty, .. }
            | Self::String { ty, .. }
            | Self::Declared { ty, .. }
            | Self::Parameter { ty, .. }
            | Self::Nothing { ty } => *ty,
        }
    }
}

impl Operand {
    /// The place of the participant; `None` for a constant.
    pub fn place(&self) -> Option<&Place> {
        match self {
            Self::Constant(_) => None,
            Self::Read(place)
            | Self::HandedOver(place)
            | Self::Observed(place)
            | Self::Lent(place) => Some(place),
        }
    }
}

impl Rvalue {
    /// The operands, in the order in which the action takes them.
    pub fn operands(&self) -> Vec<&Operand> {
        match self {
            Self::Use(operand)
            | Self::Unary { operand, .. }
            | Self::Cast { operand, .. }
            | Self::Buffer { length: operand, .. } => vec![operand],
            Self::Binary { left, right, .. } => vec![left, right],
            Self::Struct { fields, .. } => fields.iter().map(|(_, operand)| operand).collect(),
            Self::Variant { slots, .. } => slots.iter().map(|(_, operand)| operand).collect(),
        }
    }
}

impl BuiltValue {
    /// The parts, in the order in which they are written.
    pub fn operands(&self) -> Vec<&Operand> {
        match self {
            Self::Part(operand) => vec![operand],
            Self::Struct { fields, .. } => {
                fields.iter().flat_map(|(_, value)| value.operands()).collect()
            }
            Self::Variant { slots, .. } => {
                slots.iter().flat_map(|(_, value)| value.operands()).collect()
            }
            Self::Zeroes { .. } => Vec::new(),
        }
    }
}

impl TerminatorKind {
    /// The blocks that control can go on in, in the order in which the terminator names them.
    pub fn successors(&self) -> Vec<BlockId> {
        match self {
            Self::Goto(next) | Self::Call { next, .. } => vec![*next],
            Self::SwitchBool { then, otherwise, .. } => vec![*then, *otherwise],
            Self::SwitchTag { arms, otherwise, .. } => {
                arms.iter().map(|arm| arm.block).chain(*otherwise).collect()
            }
            Self::Box { built, refused, .. } => vec![*built, *refused],
            Self::Return => Vec::new(),
        }
    }
}
