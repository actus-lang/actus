use crate::lexer::SourceSpan;

use super::decl::Role;
use super::expr::Expr;
use super::expr::IfBranch;
use super::node::NodeId;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Block {
    pub statements: Vec<Stmt>,
    pub span: SourceSpan,
    pub id: NodeId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForBinding {
    pub role: Role,
    pub name: String,
    /// The declared type of the binding, as the program spells it.
    pub ty: Option<String>,
    /// The type `ty` spells, with the source spans of the type and of each of
    /// its arguments, which the spelling does not keep, so that a diagnostic
    /// about a type argument points at it (BUG-0243). The parser leaves it
    /// unresolved; plan annotation resolves every name in it to its
    /// declaration (REQ-CG-0049).
    pub written_type: Option<super::decl::TypeName>,
    pub span: SourceSpan,
    pub id: NodeId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompoundAssignmentOp {
    Add,
    Subtract,
    Multiply,
    WrappingAdd,
    WrappingSubtract,
    WrappingMultiply,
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
}

impl CompoundAssignmentOp {
    /// The binary operator `target op= value` applies.
    pub const fn binary_operator(self) -> crate::ast::BinaryOp {
        use crate::ast::BinaryOp;
        match self {
            Self::Add => BinaryOp::Add,
            Self::Subtract => BinaryOp::Subtract,
            Self::Multiply => BinaryOp::Multiply,
            Self::WrappingAdd => BinaryOp::WrappingAdd,
            Self::WrappingSubtract => BinaryOp::WrappingSubtract,
            Self::WrappingMultiply => BinaryOp::WrappingMultiply,
            Self::SaturatingAdd => BinaryOp::SaturatingAdd,
            Self::SaturatingSubtract => BinaryOp::SaturatingSubtract,
            Self::SaturatingMultiply => BinaryOp::SaturatingMultiply,
            Self::Divide => BinaryOp::Divide,
            Self::Remainder => BinaryOp::Remainder,
            Self::BitwiseAnd => BinaryOp::BitwiseAnd,
            Self::BitwiseOr => BinaryOp::BitwiseOr,
            Self::BitwiseXor => BinaryOp::BitwiseXor,
            Self::ShiftLeft => BinaryOp::ShiftLeft,
            Self::ShiftRight => BinaryOp::ShiftRight,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Place {
    Binding { name: String, span: SourceSpan, id: NodeId },
    Field { object: Box<Place>, field: String, span: SourceSpan, id: NodeId },
    Index { target: Box<Place>, index: Box<Expr>, span: SourceSpan, id: NodeId },
}

impl Place {
    pub fn span(&self) -> SourceSpan {
        match self {
            Self::Binding { span, .. } | Self::Field { span, .. } | Self::Index { span, .. } => {
                *span
            }
        }
    }

    /// REQ-CG-0048: the identity of the place inside its owner.
    pub fn id(&self) -> NodeId {
        match self {
            Self::Binding { id, .. } | Self::Field { id, .. } | Self::Index { id, .. } => *id,
        }
    }

    /// The place read as an expression. REQ-CG-0048: it is the same node, so
    /// the expression and each of its parts keep the identity of the place.
    pub fn to_expr(&self) -> Expr {
        match self {
            Self::Binding { name, span, id } => {
                Expr::Identifier { name: name.clone(), span: *span, id: *id }
            }
            Self::Field { object, field, span, id } => Expr::FieldAccess {
                object: Box::new(object.to_expr()),
                field: field.clone(),
                resolved_type: None,
                span: *span,
                id: *id,
            },
            Self::Index { target, index, span, id } => Expr::Index {
                target: Box::new(target.to_expr()),
                index: index.clone(),
                span: *span,
                id: *id,
            },
        }
    }
}

/// Who declares a binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingOrigin {
    /// The program.
    Written,
    /// The analysis, for a part of a statement that becomes a step of its own. It tracks the
    /// binding like a written one.
    Analysis,
    /// The analysis, for the read of a place that is compared before a later part of the statement
    /// runs. The binding holds the value that was read, and the place keeps its own.
    Read,
    /// The lowering, for a part of a statement that it evaluates first. The analysis does not
    /// know the binding.
    Lowering,
}

impl BindingOrigin {
    /// Whether the analysis declares the binding.
    pub fn is_generated(self) -> bool {
        matches!(self, Self::Analysis | Self::Read)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stmt {
    OwnerDecl {
        origin: BindingOrigin,
        role: Role,
        name: String,
        ty: Option<String>,
        resolved_type: Option<crate::ast::TypeName>,
        initializer: Expr,
        span: SourceSpan,
        id: NodeId,
    },
    Assignment {
        target: Place,
        value: Expr,
        span: SourceSpan,
        id: NodeId,
    },
    CompoundAssignment {
        target: Place,
        operator: CompoundAssignmentOp,
        value: Expr,
        span: SourceSpan,
        id: NodeId,
    },
    Expression {
        expression: Expr,
        span: SourceSpan,
        id: NodeId,
    },
    If {
        condition: Expr,
        then_branch: Block,
        else_branch: Option<IfBranch>,
        span: SourceSpan,
        id: NodeId,
    },
    /// REQ-OWN-0108: a `return` hands a value to the caller and names it; a `return` without a
    /// value cannot be written.
    Return {
        value: Expr,
        span: SourceSpan,
        id: NodeId,
    },
    Loop(Block),
    ForRange {
        binding: ForBinding,
        start: Expr,
        end: Box<Expr>,
        body: Block,
        span: SourceSpan,
        id: NodeId,
    },
    ForArray {
        binding: ForBinding,
        collection: Expr,
        body: Block,
        span: SourceSpan,
        id: NodeId,
    },
    Break {
        span: SourceSpan,
        id: NodeId,
    },
    Continue {
        span: SourceSpan,
        id: NodeId,
    },
    Drop {
        name: String,
        span: SourceSpan,
        id: NodeId,
    },
    Block(Block),
}

impl Stmt {
    /// The `if` value that this `if` statement is where it ends a block as the value of the
    /// block (REQ-OWN-0111, REQ-TYPE-0055): the same condition, arms, span and identity
    /// (REQ-CG-0048). `None` for any other statement, and for an `if` that hands no value
    /// over: one without `else`, or one that leaves in every arm.
    pub fn if_value(&self) -> Option<Expr> {
        let Self::If { condition, then_branch, else_branch, span, id } = self else { return None };
        let value = Expr::If {
            condition: Box::new(condition.clone()),
            then_branch: then_branch.clone(),
            else_branch: else_branch.clone(),
            reads: 0,
            span: *span,
            id: *id,
        };
        (else_branch.is_some() && !value.arms_always_leave()).then_some(value)
    }

    /// REQ-CG-0048: the identity of the statement inside its owner. A `loop`
    /// and a block statement are their block and have its identity.
    pub fn id(&self) -> NodeId {
        match self {
            Self::OwnerDecl { id, .. }
            | Self::Assignment { id, .. }
            | Self::CompoundAssignment { id, .. }
            | Self::Expression { id, .. }
            | Self::If { id, .. }
            | Self::Return { id, .. }
            | Self::ForRange { id, .. }
            | Self::ForArray { id, .. }
            | Self::Break { id, .. }
            | Self::Continue { id, .. }
            | Self::Drop { id, .. } => *id,
            Self::Loop(block) | Self::Block(block) => block.id,
        }
    }
}
