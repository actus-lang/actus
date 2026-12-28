#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntrinsicKind {
    Append,
    BufferLength,
    Crc32,
    Crc32Matches,
    ValidateFixedFrame,
    Copy,
    Print,
    Eprint,
    /// REQ-STD-0001: `println(LABEL: value)` writes the value and a newline to stdout.
    Println,
    /// REQ-STD-0002: `eprintln(LABEL: value)` writes the value and a newline to stderr.
    Eprintln,
    /// REQ-STD-0014: `flush()` writes the pending standard output; it takes no argument and has no value.
    Flush,
    Drop,
    SizeOf,
    AlignOf,
}

/// An action that the language performs and the standard library declares, as the verb
/// `meta intrinsic("<name>")` without a body (ADR-0134). The declaration carries this value from the
/// parser on, so every later stage matches on it and compares no name.
///
/// REQ-TYPE-0043
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntrinsicVerb {
    /// REQ-STD-0018: builds a value in a block of its own and returns the owner of the block.
    Box,
}

impl IntrinsicVerb {
    /// The name that `meta intrinsic("<name>")` writes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
        }
    }

    /// The intrinsic that `meta intrinsic("<name>")` names.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "box" => Some(Self::Box),
            _ => None,
        }
    }
}

/// The parameters of an intrinsic as a call writes them: `parameters` are the labels, and
/// `roles[i]` is the role the call writes for the participant of `parameters[i]`, or `None` for a
/// scalar value, which carries no role (ADR-0126). The checker binds the labels and the editor shows
/// the signature from this table (BUG-0259).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IntrinsicSpec {
    pub name: &'static str,
    pub parameters: &'static [&'static str],
    pub roles: &'static [Option<Role>],
    pub status: RegistryStatus,
}

impl IntrinsicKind {
    /// Whether the action observes a buffer that the statement makes, or one in a value that it
    /// makes, as a verb with an `abs` parameter does. The other actions on a buffer take a place.
    /// REQ-OWN-0140
    pub const fn observes_new_buffer(self) -> bool {
        matches!(self, Self::BufferLength | Self::Crc32)
    }

    pub const fn spec(self) -> IntrinsicSpec {
        match self {
            Self::Append => IntrinsicSpec {
                name: "append",
                parameters: &["handle", "byte"],
                roles: &[Some(Role::Ins), None],
                status: RegistryStatus::Active,
            },
            Self::BufferLength => IntrinsicSpec {
                name: "buffer_length",
                parameters: &["buffer"],
                roles: &[Some(Role::Abs)],
                status: RegistryStatus::Active,
            },
            Self::Crc32 => IntrinsicSpec {
                name: "crc32",
                parameters: &["buffer", "start", "end"],
                roles: &[Some(Role::Abs), None, None],
                status: RegistryStatus::Active,
            },
            Self::Crc32Matches => IntrinsicSpec {
                name: "crc32_matches",
                parameters: &["buffer", "start", "end", "expected"],
                roles: &[Some(Role::Abs), None, None, None],
                status: RegistryStatus::Active,
            },
            Self::ValidateFixedFrame => VALIDATE_FIXED_FRAME,
            Self::Copy => IntrinsicSpec {
                name: "copy",
                parameters: &["value"],
                roles: &[Some(Role::Abs)],
                status: RegistryStatus::Active,
            },
            Self::Print => output_spec("print"),
            Self::Eprint => output_spec("eprint"),
            Self::Println => output_spec("println"),
            Self::Eprintln => output_spec("eprintln"),
            Self::Flush => no_argument_spec("flush"),
            Self::Drop => IntrinsicSpec {
                name: "drop",
                parameters: &["binding"],
                roles: &[None],
                status: RegistryStatus::Active,
            },
            Self::SizeOf => no_argument_spec("size_of"),
            Self::AlignOf => no_argument_spec("align_of"),
        }
    }
}

const VALIDATE_FIXED_FRAME: IntrinsicSpec = IntrinsicSpec {
    name: "validate_fixed_frame",
    parameters: &[
        "buffer",
        "little",
        "version_offset",
        "expected_version",
        "payload_offset",
        "payload_length",
        "checksum_start",
        "checksum_end",
        "checksum_offset",
    ],
    roles: &[Some(Role::Abs), None, None, None, None, None, None, None, None],
    status: RegistryStatus::Active,
};

/// The value an output intrinsic writes is a scalar, a `String` or a `Buffer`; its label names
/// which. A scalar carries no role, and a `String` or `Buffer` is only observed, so a role written
/// for it is `abs` (REQ-OWN-0088).
const fn output_spec(name: &'static str) -> IntrinsicSpec {
    IntrinsicSpec { name, parameters: &["value"], roles: &[None], status: RegistryStatus::Active }
}

const fn no_argument_spec(name: &'static str) -> IntrinsicSpec {
    IntrinsicSpec { name, parameters: &[], roles: &[], status: RegistryStatus::Active }
}

pub fn lookup_intrinsic(name: &str) -> Option<IntrinsicKind> {
    match name {
        "append" => Some(IntrinsicKind::Append),
        "buffer_length" => Some(IntrinsicKind::BufferLength),
        "crc32" => Some(IntrinsicKind::Crc32),
        "crc32_matches" => Some(IntrinsicKind::Crc32Matches),
        "validate_fixed_frame" => Some(IntrinsicKind::ValidateFixedFrame),
        "copy" => Some(IntrinsicKind::Copy),
        "print" => Some(IntrinsicKind::Print),
        "eprint" => Some(IntrinsicKind::Eprint),
        "println" => Some(IntrinsicKind::Println),
        "eprintln" => Some(IntrinsicKind::Eprintln),
        "flush" => Some(IntrinsicKind::Flush),
        "drop" => Some(IntrinsicKind::Drop),
        "size_of" => Some(IntrinsicKind::SizeOf),
        "align_of" => Some(IntrinsicKind::AlignOf),
        _ => None,
    }
}

pub fn lookup_call_intrinsic(name: &str) -> Option<IntrinsicKind> {
    let base_name = name.split_once('[').map_or(name, |(base, _)| base);
    match lookup_intrinsic(base_name) {
        Some(
            IntrinsicKind::Append
            | IntrinsicKind::BufferLength
            | IntrinsicKind::Crc32
            | IntrinsicKind::Crc32Matches
            | IntrinsicKind::ValidateFixedFrame
            | IntrinsicKind::Copy
            | IntrinsicKind::Print
            | IntrinsicKind::Eprint
            | IntrinsicKind::Println
            | IntrinsicKind::Eprintln
            | IntrinsicKind::SizeOf
            | IntrinsicKind::AlignOf,
        ) => lookup_intrinsic(base_name),
        // `flush` is an intrinsic only as the call `flush()` without an argument, because a
        // method of a role may carry the name and is called with `self:`; `is_flush_call`
        // tells the two apart.
        Some(IntrinsicKind::Flush | IntrinsicKind::Drop) | None => None,
    }
}

/// REQ-STD-0014, REQ-TYPE-0017: whether a call is the intrinsic `flush()`: the name `flush` and
/// no argument.
pub fn is_flush_call(callee: &str, arguments: &[crate::ast::Argument]) -> bool {
    callee == "flush" && arguments.is_empty()
}
/// REQ-TYPE-0020: the call that `drop(value);` is kept as, and what it discards. The parser
/// writes the explicit discard of a fresh value (a call result, a constructor, a struct literal or
/// a buffer literal) as the call `drop(value)`, which only this form (the name `drop` and one
/// unnamed argument) makes; `drop(name)` of a binding is the statement `Stmt::Drop`.
pub fn explicit_discard_operand(expression: &crate::ast::Expr) -> Option<&crate::ast::Expr> {
    let crate::ast::Expr::Call { callee, arguments, .. } = expression else { return None };
    match arguments.as_slice() {
        [argument] if callee == "drop" && argument.name.is_none() => Some(&argument.expression),
        _ => None,
    }
}

use crate::ast::{RegistryStatus, Role};
