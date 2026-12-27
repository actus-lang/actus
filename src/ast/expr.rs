use crate::lexer::SourceSpan;

use super::decl::TypeName;
use super::node::NodeId;

use super::pattern::Pattern;
use super::stmt::Block;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Expr {
    Identifier {
        name: String,
        span: SourceSpan,
        id: NodeId,
    },
    Integer {
        value: String,
        suffix: Option<String>,
        span: SourceSpan,
        id: NodeId,
    },
    BoolLiteral {
        value: bool,
        span: SourceSpan,
        id: NodeId,
    },
    BufferLiteral {
        length: Box<Expr>,
        span: SourceSpan,
        id: NodeId,
    },
    FloatLiteral {
        value: String,
        suffix: Option<String>,
        span: SourceSpan,
        id: NodeId,
    },
    StringLiteral {
        value: String,
        span: SourceSpan,
        id: NodeId,
    },
    Grouping {
        expression: Box<Expr>,
        span: SourceSpan,
        id: NodeId,
    },
    Unary {
        operator: UnaryOp,
        expression: Box<Expr>,
        span: SourceSpan,
        id: NodeId,
    },
    Cast {
        expression: Box<Expr>,
        target: TypeName,
        span: SourceSpan,
        id: NodeId,
    },
    Binary {
        left: Box<Expr>,
        operator: BinaryOp,
        right: Box<Expr>,
        span: SourceSpan,
        id: NodeId,
    },
    Borrow {
        expression: Box<Expr>,
        span: SourceSpan,
        id: NodeId,
    },
    Try {
        expression: Box<Expr>,
        span: SourceSpan,
        id: NodeId,
    },
    Call {
        callee: String,
        resolved_type: Option<TypeName>,
        generic_arguments: Vec<TypeName>,
        arguments: Vec<Argument>,
        span: SourceSpan,
        id: NodeId,
    },
    /// The spelling `target.name(arguments)` as the parser wrote it, before
    /// names are resolved (REQ-PARSE-0004). A target that names an enum type
    /// makes it a constructor (`Expr::Constructor`, REQ-TYPE-0015); any other
    /// dotted call is the method spelling, which is rejected with `E1152`
    /// before the analysis starts (ADR-0134, REQ-TYPE-0016). It never reaches
    /// the analysis or code generation.
    DottedCall {
        target: Box<Expr>,
        /// The type the target spells when it is a type application, such as
        /// `Option[Int]` in `Option[Int].Some(1)`: unresolved, as written,
        /// with the source spans of the type and of each of its arguments,
        /// which the target's flattened spelling does not keep (BUG-0179).
        target_type: Option<TypeName>,
        name: String,
        arguments: Vec<Argument>,
        span: SourceSpan,
        id: NodeId,
    },
    /// A value of an enum type built from one of its variants: `Shape.Circle(2)`,
    /// `Option[Int].Some(1)`, `Result[Int, IoError].Ok(n)` or, without a
    /// payload, `Mode.Idle`. The parser records the spelling as written, a
    /// dotted call or a field access; the resolution of names that precedes
    /// analysis turns it into this node once its target names an enum type
    /// (REQ-TYPE-0015). A constructor is not an action and has no roles: it
    /// assembles a value from its payload.
    ///
    /// `Ok(1)` and `Err(2)`, which the parser records as calls, are constructors of a `Result`
    /// whose type is the one of their place (REQ-TYPE-0094).
    Constructor {
        /// The enum type with its type arguments, spelled as written
        /// (`ns::Outcome[Int]` keeps its module path) and resolved. `None` for an `Ok` or an
        /// `Err` that names no type; the analysis finds the type and writes it here.
        enum_type: Option<TypeName>,
        variant: String,
        /// The payload; a variant without one has no arguments.
        arguments: Vec<Argument>,
        /// REQ-TYPE-0071: whether the constructor is written with parentheses, which say that the
        /// variant has a payload, also when none of its slots takes an argument.
        parentheses: bool,
        span: SourceSpan,
        id: NodeId,
    },
    StructLit {
        name: String,
        type_arguments: Vec<TypeName>,
        resolved_type: Option<TypeName>,
        fields: Vec<StructFieldInit>,
        span: SourceSpan,
        id: NodeId,
    },
    FieldAccess {
        object: Box<Expr>,
        field: String,
        /// The enum type the object names once resolved. Before resolution it
        /// carries the type an object that is a type application spells,
        /// unresolved and with the source spans of its arguments, as the type
        /// of an owner does (BUG-0179).
        resolved_type: Option<TypeName>,
        span: SourceSpan,
        id: NodeId,
    },
    Index {
        target: Box<Expr>,
        index: Box<Expr>,
        span: SourceSpan,
        id: NodeId,
    },
    Case {
        mode: CaseMode,
        subject: Box<Expr>,
        branches: Vec<CaseBranch>,
        /// REQ-CG-0036: how many steps of a path every arm reads of the participant that it
        /// chooses, because the conditional was written before that path; 0 as a program writes it.
        reads: usize,
        span: SourceSpan,
        id: NodeId,
    },
    If {
        condition: Box<Expr>,
        then_branch: Block,
        else_branch: Option<IfBranch>,
        /// As the `reads` of a `case`.
        reads: usize,
        span: SourceSpan,
        id: NodeId,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IfBranch {
    Block(Block),
    ElseIf(Box<Expr>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaseMode {
    Plain,
    Abs,
    Dat,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseBranch {
    pub pattern: Pattern,
    pub guard: Option<Box<Expr>>,
    pub body: CaseBody,
    pub span: SourceSpan,
    pub id: NodeId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CaseBody {
    Expression(Box<Expr>),
    Block(Block),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryOp {
    /// `+`: traps when the result does not fit the integer type (ADR-0115).
    Add,
    Subtract,
    Multiply,
    /// `+%`: the result modulo 2^N.
    WrappingAdd,
    WrappingSubtract,
    WrappingMultiply,
    /// `+|`: the result clamped to the type's bounds.
    SaturatingAdd,
    SaturatingSubtract,
    SaturatingMultiply,
    Divide,
    Remainder,
    BitwiseAnd,
    BitwiseOr,
    BitwiseXor,
    ShiftLeft,
    ShiftRight,
    LessThan,
    LessEquals,
    GreaterThan,
    GreaterEquals,
    Equals,
    NotEquals,
    LogicalAnd,
    LogicalOr,
}

impl Expr {
    /// The digits of an integer literal: the literal itself, or what stands under any number of
    /// `-` and parentheses. The sign is part of the literal and no other operator is: `~5` is
    /// the operator `~` over an `Int`, and `~5u8` the same operator over a `u8`.
    /// REQ-CG-0055, REQ-TYPE-0065
    pub fn integer_literal(&self) -> Option<&Self> {
        match self {
            Self::Integer { .. } => Some(self),
            Self::Grouping { expression, .. }
            | Self::Unary { operator: UnaryOp::Negate, expression, .. } => {
                expression.integer_literal()
            }
            _ => None,
        }
    }

    /// The suffix of an integer literal ([`Expr::integer_literal`]).
    pub fn integer_literal_suffix(&self) -> Option<&str> {
        match self.integer_literal()? {
            Self::Integer { suffix, .. } => suffix.as_deref(),
            _ => None,
        }
    }

    /// An unsuffixed integer literal ([`Expr::integer_literal`]). Such an operand takes the
    /// integer type of the other operand of an arithmetic or bitwise operator (ADR-0119). A
    /// cast is not one: it has the type it names.
    pub fn is_plain_integer_literal(&self) -> bool {
        self.integer_literal().is_some() && self.integer_literal_suffix().is_none()
    }

    /// A floating literal without a suffix. It takes the floating type of the place that
    /// receives it (REQ-CG-0058). A negated one is the operator `-` over an `f64`.
    pub fn is_plain_float_literal(&self) -> bool {
        matches!(self, Self::FloatLiteral { suffix: None, .. })
    }

    /// A numeric literal that takes its type from the place that receives it.
    pub fn is_plain_numeric_literal(&self) -> bool {
        self.is_plain_integer_literal() || self.is_plain_float_literal()
    }
}

impl BinaryOp {
    /// The wrapping and saturating operators, which take integers only.
    pub const fn is_integer_only_arithmetic(self) -> bool {
        matches!(
            self,
            Self::WrappingAdd
                | Self::WrappingSubtract
                | Self::WrappingMultiply
                | Self::SaturatingAdd
                | Self::SaturatingSubtract
                | Self::SaturatingMultiply
        )
    }

    pub const fn is_relational(self) -> bool {
        matches!(self, Self::LessThan | Self::LessEquals | Self::GreaterThan | Self::GreaterEquals)
    }

    /// The relational operators and `==` / `!=`. Two integer operands of one
    /// of these have one integer type (ADR-0120).
    pub const fn is_comparison(self) -> bool {
        self.is_relational() || matches!(self, Self::Equals | Self::NotEquals)
    }

    /// The arithmetic, wrapping, saturating and bitwise operators, whose two
    /// operands must have one integer type (ADR-0119). Shifts, comparisons
    /// and logical operators are not in this family.
    pub const fn requires_same_operand_type(self) -> bool {
        !matches!(
            self,
            Self::ShiftLeft
                | Self::ShiftRight
                | Self::LessThan
                | Self::LessEquals
                | Self::GreaterThan
                | Self::GreaterEquals
                | Self::Equals
                | Self::NotEquals
                | Self::LogicalAnd
                | Self::LogicalOr
        )
    }

    /// The operator as written in source.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::WrappingAdd => "+%",
            Self::WrappingSubtract => "-%",
            Self::WrappingMultiply => "*%",
            Self::SaturatingAdd => "+|",
            Self::SaturatingSubtract => "-|",
            Self::SaturatingMultiply => "*|",
            Self::Divide => "/",
            Self::Remainder => "%",
            Self::BitwiseAnd => "&",
            Self::BitwiseOr => "|",
            Self::BitwiseXor => "^",
            Self::ShiftLeft => "<<",
            Self::ShiftRight => ">>",
            Self::LessThan => "<",
            Self::LessEquals => "<=",
            Self::GreaterThan => ">",
            Self::GreaterEquals => ">=",
            Self::Equals => "==",
            Self::NotEquals => "!=",
            Self::LogicalAnd => "&&",
            Self::LogicalOr => "||",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnaryOp {
    /// `-`: traps when the negation does not fit, such as `-MIN` (ADR-0115).
    Negate,
    /// `-%`: the negation modulo 2^N.
    WrappingNegate,
    LogicalNot,
    BitwiseNot,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Argument {
    pub name: Option<String>,
    pub role: Option<super::decl::Role>,
    pub role_span: Option<SourceSpan>,
    pub role_resolution: ArgumentRoleResolution,
    pub expression: Expr,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArgumentRoleResolution {
    Unspecified,
    Explicit,
    Inferred,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructFieldInit {
    pub name: String,
    pub value: Expr,
    pub span: SourceSpan,
}

impl Expr {
    /// The text of the expression.
    pub fn span(&self) -> SourceSpan {
        match self {
            Self::Identifier { span, .. }
            | Self::Integer { span, .. }
            | Self::BoolLiteral { span, .. }
            | Self::BufferLiteral { span, .. }
            | Self::FloatLiteral { span, .. }
            | Self::StringLiteral { span, .. }
            | Self::Grouping { span, .. }
            | Self::Unary { span, .. }
            | Self::Binary { span, .. }
            | Self::Borrow { span, .. }
            | Self::Try { span, .. }
            | Self::Call { span, .. }
            | Self::DottedCall { span, .. }
            | Self::Constructor { span, .. }
            | Self::StructLit { span, .. }
            | Self::FieldAccess { span, .. }
            | Self::Index { span, .. }
            | Self::Case { span, .. }
            | Self::Cast { span, .. }
            | Self::If { span, .. } => *span,
        }
    }

    /// REQ-CG-0048: the identity of the expression inside its owner.
    pub fn id(&self) -> NodeId {
        match self {
            Self::Identifier { id, .. }
            | Self::Integer { id, .. }
            | Self::BoolLiteral { id, .. }
            | Self::BufferLiteral { id, .. }
            | Self::FloatLiteral { id, .. }
            | Self::StringLiteral { id, .. }
            | Self::Grouping { id, .. }
            | Self::Unary { id, .. }
            | Self::Binary { id, .. }
            | Self::Borrow { id, .. }
            | Self::Try { id, .. }
            | Self::Call { id, .. }
            | Self::DottedCall { id, .. }
            | Self::Constructor { id, .. }
            | Self::StructLit { id, .. }
            | Self::FieldAccess { id, .. }
            | Self::Index { id, .. }
            | Self::Case { id, .. }
            | Self::Cast { id, .. }
            | Self::If { id, .. } => *id,
        }
    }
}
