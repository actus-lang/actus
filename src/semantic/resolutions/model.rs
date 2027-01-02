//! What a call and a variant name (ADR-0148, step M1): the callee of a call with the parameter
//! that each argument stands for, and the enum and the variant of a constructor or a pattern with
//! the slot that each argument or sub-pattern stands for.

use crate::ast::{DeclarationId, HeldType, IntrinsicKind, Role, TypeId};

use super::callable::{CallableId, MethodId};

/// REQ-CG-0091: what a call names. It holds no spelling, so it says the same in every unit.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Callee {
    /// The body of a verb or of a performed method, or a C function.
    Callable(CallableId),
    /// A method of the role that bounds the type parameter `parameter`. Only a generic verb as it
    /// is written names one: an instance names the method that its type performs.
    Bound { method: MethodId, parameter: DeclarationId },
    /// A method called on a `dynamic` participant.
    Dynamic { method: MethodId },
    /// An action of the language.
    Language(LanguageAction),
}

/// An action that the language performs (REQ-CG-0091). It has no body.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum LanguageAction {
    /// Writes a value to the console, and a new line after it when `newline` says so.
    Print { stream: ConsoleStream, newline: bool, form: ConsoleForm },
    /// Writes the pending standard output.
    Flush,
    /// The size of a type.
    SizeOf(HeldType),
    /// The alignment of a type.
    AlignOf(HeldType),
    /// Appends a byte to a buffer.
    Append,
    /// The number of bytes of a buffer.
    BufferLength,
    /// The checksum of a range of a buffer.
    Crc32,
    /// Whether a range of a buffer has a checksum.
    Crc32Matches,
    /// Whether a buffer holds a frame with fixed offsets.
    ValidateFixedFrame,
    /// Duplicates a value of a copy type.
    Copy,
    /// Ends a value that nothing holds, `drop(value);`.
    Drop,
    /// Builds a value of a type in a block of its own, `box(value: ..)`.
    Box(HeldType),
    /// Places a value in an arena.
    Place,
    /// Views a range of a buffer.
    RawSlice,
    /// Makes an array of zeroes, `Array[T, N]()`.
    MakeArray,
    /// Makes an arena, `Arena[Region]()`.
    MakeArena,
    /// Empties an arena, whose storage stays: an `Arena[N]()` that is assigned to a place with an
    /// arena (REQ-CLEAN-0068).
    EmptyArena,
}

/// The console stream that a console action writes to.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ConsoleStream {
    Output,
    Error,
}

/// The form of a console action, which the labels of its arguments write.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ConsoleForm {
    /// `value:`, for a value of any kind that the console writes.
    Value,
    String,
    Int,
    Byte,
    Bool,
    Buffer,
    /// `format:` and `int:`.
    FormattedInt,
    /// `format:` and `bool:`.
    FormattedBool,
}

impl ConsoleForm {
    /// The form of a console action whose arguments have the labels `labels`.
    pub(in crate::semantic) fn of_labels(labels: &[Option<&str>]) -> Option<Self> {
        match labels {
            [Some("value")] => Some(Self::Value),
            [Some("string")] => Some(Self::String),
            [Some("int")] => Some(Self::Int),
            [Some("byte")] => Some(Self::Byte),
            [Some("bool")] => Some(Self::Bool),
            [Some("buffer")] => Some(Self::Buffer),
            [Some("format"), Some("int")] => Some(Self::FormattedInt),
            [Some("format"), Some("bool")] => Some(Self::FormattedBool),
            _ => None,
        }
    }

    /// The roles of the arguments: a `String` or a `Buffer` is observed, and a scalar carries no
    /// role. The value of `value:` can be either, so it has none here.
    const fn roles(self) -> &'static [Option<Role>] {
        match self {
            Self::String | Self::Buffer => &[Some(Role::Abs)],
            Self::Value | Self::Int | Self::Byte | Self::Bool => &[None],
            Self::FormattedInt | Self::FormattedBool => &[Some(Role::Abs), None],
        }
    }
}

impl LanguageAction {
    /// The action that a call of the intrinsic `kind` names, when the kind alone says it.
    pub(in crate::semantic) fn of_intrinsic(kind: IntrinsicKind) -> Option<Self> {
        match kind {
            IntrinsicKind::Append => Some(Self::Append),
            IntrinsicKind::BufferLength => Some(Self::BufferLength),
            IntrinsicKind::Crc32 => Some(Self::Crc32),
            IntrinsicKind::Crc32Matches => Some(Self::Crc32Matches),
            IntrinsicKind::ValidateFixedFrame => Some(Self::ValidateFixedFrame),
            IntrinsicKind::Copy => Some(Self::Copy),
            IntrinsicKind::Drop => Some(Self::Drop),
            IntrinsicKind::Flush => Some(Self::Flush),
            IntrinsicKind::Print
            | IntrinsicKind::Eprint
            | IntrinsicKind::Println
            | IntrinsicKind::Eprintln
            | IntrinsicKind::SizeOf
            | IntrinsicKind::AlignOf => None,
        }
    }

    /// Whether the action gives a new value that nobody holds: a written copy, an array and a box.
    /// REQ-OWN-0038
    pub(in crate::semantic) fn makes_owned_value(self) -> bool {
        matches!(self, Self::Copy | Self::MakeArray | Self::Box(_))
    }

    /// REQ-CG-0094: the role in which the action takes each of its parameters; `None` for a scalar,
    /// which is a value and carries no role.
    pub(crate) fn roles(self) -> &'static [Option<Role>] {
        match self {
            Self::Print { form, .. } => form.roles(),
            Self::Append => IntrinsicKind::Append.spec().roles,
            Self::BufferLength => IntrinsicKind::BufferLength.spec().roles,
            Self::Crc32 => IntrinsicKind::Crc32.spec().roles,
            Self::Crc32Matches => IntrinsicKind::Crc32Matches.spec().roles,
            Self::ValidateFixedFrame => IntrinsicKind::ValidateFixedFrame.spec().roles,
            Self::Copy => IntrinsicKind::Copy.spec().roles,
            Self::Drop => IntrinsicKind::Drop.spec().roles,
            Self::Box(_) => &[Some(Role::Dat)],
            Self::Place => &[Some(Role::Ins), Some(Role::Dat)],
            Self::EmptyArena => &[Some(Role::Ins)],
            Self::RawSlice => &[Some(Role::Abs), None, None],
            Self::Flush
            | Self::SizeOf(_)
            | Self::AlignOf(_)
            | Self::MakeArray
            | Self::MakeArena => &[],
        }
    }
}

/// REQ-CG-0090, REQ-CG-0091: what a judged call names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedCall {
    pub callee: Callee,
    /// For each argument, in the order they are written, the place of the parameter that it stands
    /// for.
    pub parameters: Vec<usize>,
}

/// REQ-CG-0092: what a judged constructor or a judged pattern of a variant names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedVariant {
    pub enum_type: TypeId,
    /// The place of the variant in the declaration of the enum. It is not the tag: `Option` declares
    /// `Some` first and gives it the tag 1.
    pub variant: usize,
    /// For each argument or sub-pattern, in the order they are written, the place of the payload
    /// slot that it stands for.
    pub slots: Vec<usize>,
}

/// REQ-CG-0090, REQ-CG-0092: what a judged node names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Resolution {
    Call(ResolvedCall),
    Variant(ResolvedVariant),
}
