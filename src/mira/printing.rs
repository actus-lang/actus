//! The text of a body, for a reader and for the snapshot tests. It holds no address and no order
//! of a run, so one body has one text.
//! REQ-CG-0104

use std::fmt::{self, Display, Formatter};

use crate::ast::{DeclarationIdentity, DispatchMode, HeldType, Role, TypeId, UnaryOp};
use crate::semantic::{CallableId, Callee, ConsoleForm, ConsoleStream, LanguageAction};

use super::action::{Argument, BuiltValue, Constant, Operand, Origin, Rvalue, Source};
use super::action::{Statement, StatementKind, Terminator, TerminatorKind};
use super::body::{Block, BlockId, Body, Local, LocalId, LocalKind};
use super::place::{Part, Place};

impl Display for LocalId {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "_{}", self.0)
    }
}

impl Display for BlockId {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "block {}", self.0)
    }
}

impl Display for Body {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "body {}", self.name)?;
        for (place, local) in self.locals.iter().enumerate() {
            writeln!(formatter, "    {}: {local}", LocalId(place))?;
        }
        for (place, block) in self.blocks.iter().enumerate() {
            write!(formatter, "{}:\n{block}", BlockId(place))?;
        }
        Ok(())
    }
}

impl Display for Local {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match &self.kind {
            LocalKind::Parameter { name, .. } => write!(formatter, "parameter {name}, ")?,
            LocalKind::Result => write!(formatter, "result, ")?,
            LocalKind::Binding { name } => write!(formatter, "binding {name}, ")?,
            LocalKind::Temporary => write!(formatter, "temporary, ")?,
        }
        write_role(formatter, self.role.as_ref())?;
        write_type(formatter, self.ty)
    }
}

impl Display for Block {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        for Statement { kind, source } in &self.statements {
            writeln!(formatter, "    {kind}{source}")?;
        }
        let Terminator { kind, source } = &self.terminator;
        writeln!(formatter, "    {kind}{source}")
    }
}

/// Only what the program does not write itself is noted.
impl Display for Source {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self.origin {
            Origin::Written => "",
            Origin::Try(_) => "    # of `?`",
            Origin::Conditional(_) => "    # of a choice",
            Origin::Loop(_) => "    # of a loop",
            Origin::ScopeEnd(_) => "    # of the end of a scope",
        })
    }
}

impl Display for StatementKind {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Assign { target, value } => write!(formatter, "{target} = {value}"),
            Self::StorageLive(local) => write!(formatter, "storage {local}"),
            Self::StorageDead(local) => write!(formatter, "no storage {local}"),
            Self::End(place) => write!(formatter, "end {place}"),
            Self::Free(place) => write!(formatter, "free {place}"),
        }
    }
}

impl Display for TerminatorKind {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Goto(next) => write!(formatter, "go to {next}"),
            Self::SwitchBool { condition, then, otherwise } => {
                write!(formatter, "if {condition} go to {then}, otherwise {otherwise}")
            }
            Self::SwitchTag { subject, arms, otherwise } => {
                write!(formatter, "case {subject}")?;
                for arm in arms {
                    write!(formatter, ", variant {} go to {}", arm.variant, arm.block)?;
                }
                match otherwise {
                    Some(otherwise) => write!(formatter, ", otherwise {otherwise}"),
                    None => Ok(()),
                }
            }
            Self::Call { callee, arguments, result, next } => {
                if let Some(result) = result {
                    write!(formatter, "{result} = ")?;
                }
                write!(formatter, "call ")?;
                write_callee(formatter, callee)?;
                write_list(formatter, ("(", ")"), arguments)?;
                write!(formatter, ", go to {next}")
            }
            Self::Box { value, result, built, refused, .. } => {
                write!(formatter, "{result} = box {value}, go to {built}")?;
                match built == refused {
                    true => Ok(()),
                    false => write!(formatter, ", without a block go to {refused}"),
                }
            }
            Self::Return => write!(formatter, "return"),
        }
    }
}

impl Display for Argument {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        if self.parameter.dispatch == DispatchMode::Dynamic {
            formatter.write_str("dynamic ")?;
        }
        write_role(formatter, self.parameter.role.as_ref())?;
        write!(formatter, "{}", self.operand)
    }
}

impl Display for Operand {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Constant(constant) => write!(formatter, "{constant}"),
            Self::Read(place) => write!(formatter, "{place}"),
            Self::HandedOver(place) => write!(formatter, "hand over {place}"),
            Self::Observed(place) => write!(formatter, "observe {place}"),
            Self::Lent(place) => write!(formatter, "lend {place}"),
        }
    }
}

impl Display for Constant {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integer { magnitude, negative, .. } => {
                write!(formatter, "{}{magnitude}: ", if *negative { "-" } else { "" })?;
            }
            Self::Parameter { name, .. } => write!(formatter, "{name}: ")?,
            Self::Nothing { .. } => write!(formatter, "nothing: ")?,
            Self::Float { bits, .. } => write!(formatter, "{:?}: ", f64::from_bits(*bits))?,
            Self::Bool { value, .. } => write!(formatter, "{value}: ")?,
            Self::String { value, .. } => write!(formatter, "{value:?}: ")?,
            Self::Declared { constant, .. } => {
                write_declaration(formatter, constant.identity())?;
                write!(formatter, ": ")?;
            }
        }
        write_type(formatter, self.ty())
    }
}

impl Display for Rvalue {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Use(operand) => write!(formatter, "{operand}"),
            Self::Unary { operator, operand } => {
                let symbol = match operator {
                    UnaryOp::Negate => "-",
                    UnaryOp::WrappingNegate => "-%",
                    UnaryOp::LogicalNot => "!",
                    UnaryOp::BitwiseNot => "~",
                };
                write!(formatter, "{symbol} {operand}")
            }
            Self::Binary { operator, left, right } => {
                write!(formatter, "{left} {} {right}", operator.symbol())
            }
            Self::Cast { operand, target } => {
                write!(formatter, "{operand} as ")?;
                write_type(formatter, *target)
            }
            Self::Struct { ty, fields } => {
                write_type(formatter, *ty)?;
                let fields = fields.iter().map(|(name, operand)| format!("{name}: {operand}"));
                write_list(formatter, (" { ", " }"), &fields.collect::<Vec<_>>())
            }
            Self::Variant { ty, variant, slots } => {
                write_type(formatter, *ty)?;
                write!(formatter, " variant {variant}")?;
                let slots = slots.iter().map(|(slot, operand)| format!("{slot}: {operand}"));
                write_list(formatter, ("(", ")"), &slots.collect::<Vec<_>>())
            }
            Self::Buffer { length, ty } => {
                write_type(formatter, *ty)?;
                write!(formatter, "[{length}]")
            }
        }
    }
}

impl Display for BuiltValue {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Part(operand) => write!(formatter, "{operand}"),
            Self::Struct { ty, fields } => {
                write_type(formatter, *ty)?;
                let fields = fields.iter().map(|(name, value)| format!("{name}: {value}"));
                write_list(formatter, (" { ", " }"), &fields.collect::<Vec<_>>())
            }
            Self::Variant { ty, variant, slots } => {
                write_type(formatter, *ty)?;
                write!(formatter, " variant {variant}")?;
                let slots = slots.iter().map(|(slot, value)| format!("{slot}: {value}"));
                write_list(formatter, ("(", ")"), &slots.collect::<Vec<_>>())
            }
            Self::Zeroes { ty } => {
                write_type(formatter, *ty)?;
                write!(formatter, " of zeroes")
            }
        }
    }
}

impl Display for Place {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.local)?;
        for projection in &self.path {
            match &projection.part {
                Part::Field { name } => write!(formatter, ".{name}")?,
                Part::Payload { variant, slot } => {
                    write!(formatter, ".(variant {variant}, slot {slot})")?;
                }
                Part::Element { index } => write!(formatter, "[{index}]")?,
                Part::Contents => write!(formatter, ".contents")?,
            }
        }
        Ok(())
    }
}

fn write_callee(formatter: &mut Formatter<'_>, callee: &Callee) -> fmt::Result {
    match callee {
        Callee::Callable(CallableId::Verb { verb, type_arguments }) => {
            write_declaration(formatter, verb.identity())?;
            write_type_arguments(formatter, type_arguments)
        }
        Callee::Callable(CallableId::Performed { method, target }) => {
            write_type(formatter, *target)?;
            write!(formatter, ".{}", method.name)
        }
        Callee::Bound { method, parameter } => {
            write_declaration(formatter, parameter.identity())?;
            write!(formatter, ".{}", method.name)
        }
        Callee::Dynamic { method } => write!(formatter, "dynamic {}", method.name),
        Callee::Language(action) => write_action(formatter, *action),
    }
}

/// The action of the language by the name that a program calls it by, with the form of what a
/// console action writes and with the type that an action is given.
fn write_action(formatter: &mut Formatter<'_>, action: LanguageAction) -> fmt::Result {
    let name = match action {
        LanguageAction::Print { stream, newline, form } => {
            let error = if stream == ConsoleStream::Error { "e" } else { "" };
            let line = if newline { "ln" } else { "" };
            return write!(formatter, "{error}print{line} {}", form_name(form));
        }
        LanguageAction::Flush => "flush",
        LanguageAction::SizeOf(_) => "size_of",
        LanguageAction::AlignOf(_) => "align_of",
        LanguageAction::Append => "append",
        LanguageAction::BufferLength => "buffer_length",
        LanguageAction::Crc32 => "crc32",
        LanguageAction::Crc32Matches => "crc32_matches",
        LanguageAction::ValidateFixedFrame => "validate_fixed_frame",
        LanguageAction::Copy => "copy",
        LanguageAction::Drop => "drop",
        LanguageAction::Box(_) => "box",
        LanguageAction::Place => "place",
        LanguageAction::RawSlice => "raw_slice",
        LanguageAction::MakeArray => "make array",
        LanguageAction::MakeArena => "make arena",
        LanguageAction::EmptyArena => "empty arena",
    };
    formatter.write_str(name)?;
    match action {
        LanguageAction::SizeOf(given)
        | LanguageAction::AlignOf(given)
        | LanguageAction::Box(given) => write_type_arguments(formatter, &[given]),
        _ => Ok(()),
    }
}

/// The labels that a program writes for the form.
fn form_name(form: ConsoleForm) -> &'static str {
    match form {
        ConsoleForm::Value => "value",
        ConsoleForm::String => "string",
        ConsoleForm::Int => "int",
        ConsoleForm::Byte => "byte",
        ConsoleForm::Bool => "bool",
        ConsoleForm::Buffer => "buffer",
        ConsoleForm::FormattedInt => "format int",
        ConsoleForm::FormattedBool => "format bool",
    }
}

/// The type as its declaration names it, with the module of a declared one.
fn write_type(formatter: &mut Formatter<'_>, ty: TypeId) -> fmt::Result {
    write_declaration(formatter, ty.declaration().identity())?;
    write_type_arguments(formatter, ty.arguments())
}

fn write_type_arguments(formatter: &mut Formatter<'_>, arguments: &[HeldType]) -> fmt::Result {
    for (place, argument) in arguments.iter().enumerate() {
        formatter.write_str(if place == 0 { "[" } else { ", " })?;
        write_role(formatter, argument.holding.role().as_ref())?;
        write_type(formatter, argument.ty)?;
    }
    formatter.write_str(if arguments.is_empty() { "" } else { "]" })
}

fn write_declaration(formatter: &mut Formatter<'_>, identity: &DeclarationIdentity) -> fmt::Result {
    match identity {
        DeclarationIdentity::Declaration(path) => {
            write!(formatter, "{}::{}", path.module_path(), path.name())
        }
        DeclarationIdentity::Builtin { name }
        | DeclarationIdentity::GenericParameter { name, .. } => formatter.write_str(name),
        DeclarationIdentity::Const { value } => formatter.write_str(value),
        DeclarationIdentity::Unknown { spelling } => write!(formatter, "unknown {spelling}"),
    }
}

fn write_role(formatter: &mut Formatter<'_>, role: Option<&Role>) -> fmt::Result {
    formatter.write_str(match role {
        None => "",
        Some(Role::Erg) => "erg ",
        Some(Role::Abs) => "abs ",
        Some(Role::Ins) => "ins ",
        Some(Role::Dat) => "dat ",
    })
}

fn write_list(
    formatter: &mut Formatter<'_>,
    (open, close): (&str, &str),
    members: &[impl Display],
) -> fmt::Result {
    formatter.write_str(open)?;
    for (place, member) in members.iter().enumerate() {
        formatter.write_str(if place == 0 { "" } else { ", " })?;
        write!(formatter, "{member}")?;
    }
    formatter.write_str(close)
}
