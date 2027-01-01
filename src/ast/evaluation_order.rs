//! The order in which the parts of an expression are evaluated (ADR-0133,
//! REQ-CG-0038, REQ-CG-0039).
//!
//! Every part is evaluated once, in the order it is written. A part that has
//! to become a step of its own, a conditional value or a `?`, runs before the
//! statement it stands in, so what is written before it has to be settled
//! before it: its value is held, or it names something that the later parts
//! cannot change. The two rewritings that make such steps, the one of a `?`
//! before analysis (`semantic::nested_tries`) and the one of a conditional
//! value before its lowering (`codegen::body::case::hoist`), both take the
//! parts and their order from here.

use std::collections::BTreeSet;

use crate::lexer::SourceSpan;

use super::{
    Argument, BinaryOp, Block, CaseBody, CaseBranch, CaseMode, Expr, IfBranch, Node, NodeId,
    NodeIds, Place, Role, Stmt, UnaryOp, WrittenValue,
};

impl Expr {
    /// The parts of the expression that are always evaluated, in the order
    /// they are evaluated. A part that runs on one path only, an arm of a
    /// conditional or the right operand of `&&` and `||`, is not one of them.
    pub fn evaluated_parts(&self) -> Vec<&Expr> {
        match self {
            Self::Call { arguments, .. } | Self::Constructor { arguments, .. } => {
                arguments.iter().map(|argument| &argument.expression).collect()
            }
            Self::StructLit { fields, .. } => fields.iter().map(|field| &field.value).collect(),
            Self::Binary { left, operator, .. } if operator.is_logical() => vec![left],
            Self::Binary { left, right, .. } => vec![left, right],
            Self::Index { target, index, .. } => vec![target, index],
            Self::If { condition: part, .. }
            | Self::Case { subject: part, .. }
            | Self::Grouping { expression: part, .. }
            | Self::Unary { expression: part, .. }
            | Self::Cast { expression: part, .. }
            | Self::Borrow { expression: part, .. }
            | Self::Try { expression: part, .. }
            | Self::BufferLiteral { length: part, .. }
            | Self::FieldAccess { object: part, .. } => vec![part],
            _ => Vec::new(),
        }
    }

    /// [`Expr::evaluated_parts`], to be rewritten.
    pub fn evaluated_parts_mut(&mut self) -> Vec<&mut Expr> {
        match self {
            Self::Call { arguments, .. } | Self::Constructor { arguments, .. } => {
                arguments.iter_mut().map(|argument| &mut argument.expression).collect()
            }
            Self::StructLit { fields, .. } => {
                fields.iter_mut().map(|field| &mut field.value).collect()
            }
            Self::Binary { left, operator, right, .. } => {
                if operator.is_logical() {
                    vec![left]
                } else {
                    vec![left, right]
                }
            }
            Self::Index { target, index, .. } => vec![target, index],
            Self::If { condition: part, .. }
            | Self::Case { subject: part, .. }
            | Self::Grouping { expression: part, .. }
            | Self::Unary { expression: part, .. }
            | Self::Cast { expression: part, .. }
            | Self::Borrow { expression: part, .. }
            | Self::Try { expression: part, .. }
            | Self::BufferLiteral { length: part, .. }
            | Self::FieldAccess { object: part, .. } => vec![part],
            _ => Vec::new(),
        }
    }

    /// The `if` that evaluates the right operand of an `&&` or an `||` only
    /// when the left one does not decide: `if left { right } else { false }`,
    /// and `if left { true } else { right }`. Its blocks have no text of their
    /// own, so they stand at empty ranges: at the start of the right operand,
    /// and at the end of the left one. Each is the place of one block only
    /// (REQ-CG-0044).
    ///
    /// REQ-CG-0048: the `if` is the operator in another form, so it keeps the
    /// identity of the operator, `id`. Its blocks, the statements of these and
    /// the constant are new nodes, which take their identities from `ids`.
    /// REQ-CG-0040
    pub fn short_circuit(
        (left, operator, right): (Expr, BinaryOp, Expr),
        (span, id): (SourceSpan, NodeId),
        ids: &mut NodeIds,
    ) -> Expr {
        let (decided, undecided) = (left.span().end, right.span().start);
        let (decided, undecided) =
            (SourceSpan::new(decided, decided), SourceSpan::new(undecided, undecided));
        let mut arm = |expression: Expr, place| {
            let span = expression.span();
            let statement = Stmt::Expression { expression, span, id: ids.fresh() };
            Block { statements: vec![statement], span: place, id: ids.fresh() }
        };
        let evaluated = arm(right, undecided);
        let mut constant = |value| {
            let literal = Self::BoolLiteral { value, span: decided, id: ids.fresh() };
            let statement =
                Stmt::Expression { expression: literal, span: decided, id: ids.fresh() };
            Block { statements: vec![statement], span: decided, id: ids.fresh() }
        };
        let (then_branch, else_branch) = match operator {
            BinaryOp::LogicalAnd => (evaluated, constant(false)),
            _ => (constant(true), evaluated),
        };
        Self::If {
            condition: Box::new(left),
            then_branch,
            else_branch: Some(IfBranch::Block(else_branch)),
            reads: 0,
            span,
            id,
        }
    }

    /// Takes the expression out of the place it stands in, which a caller
    /// fills again before anything reads it. REQ-CG-0048: until then the place
    /// holds a node without a meaning that has the identity of the expression
    /// taken, so no identity of the owner is given twice and none is spent.
    pub(crate) fn take(&mut self) -> Expr {
        let vacated = Self::BoolLiteral { value: false, span: self.span(), id: self.id() };
        std::mem::replace(self, vacated)
    }

    /// Whether the expression is an `&&` or an `||` written as
    /// [`Expr::short_circuit`]: both of its blocks stand at empty ranges, as
    /// no block that a program writes does.
    pub fn is_short_circuit(&self) -> bool {
        let is_empty = |block: &Block| block.span.start == block.span.end;
        matches!(self, Self::If { then_branch, else_branch: Some(IfBranch::Block(block)), .. }
            if is_empty(then_branch) && is_empty(block))
    }

    /// Whether the value of the expression is known when the program is
    /// compiled: it reads nothing, does nothing and is the same wherever it
    /// is evaluated.
    pub fn is_compile_time_constant(&self) -> bool {
        match self {
            Self::Integer { .. }
            | Self::FloatLiteral { .. }
            | Self::BoolLiteral { .. }
            | Self::StringLiteral { .. } => true,
            Self::Grouping { expression, .. }
            | Self::Unary { expression, .. }
            | Self::Cast { expression, .. } => expression.is_compile_time_constant(),
            Self::Binary { left, right, .. } => {
                left.is_compile_time_constant() && right.is_compile_time_constant()
            }
            _ => match self.written_value() {
                Some(WrittenValue::ZeroedArray) => true,
                Some(WrittenValue::Variant { arguments, .. }) => arguments.is_empty(),
                _ => false,
            },
        }
    }

    /// Whether the expression computes a scalar from literals, the reads of
    /// bindings and operators that cannot trap: evaluating it on a path that
    /// does not need it changes nothing (REQ-CG-0009).
    pub fn is_harmless_value(&self) -> bool {
        match self {
            Self::Identifier { .. }
            | Self::Integer { .. }
            | Self::BoolLiteral { .. }
            | Self::FloatLiteral { .. }
            | Self::StringLiteral { .. } => true,
            Self::Grouping { expression, .. }
            | Self::Unary { operator: UnaryOp::LogicalNot, expression, .. } => {
                expression.is_harmless_value()
            }
            Self::Unary { operator: UnaryOp::Negate, expression, .. } => {
                matches!(expression.as_ref(), Self::Integer { .. } | Self::FloatLiteral { .. })
            }
            Self::Binary { left, operator, right, .. } => {
                (operator.is_comparison() || operator.is_logical())
                    && left.is_harmless_value()
                    && right.is_harmless_value()
            }
            _ => false,
        }
    }

    /// The binding that the place the expression names belongs to: `a` for
    /// `a`, `a.b` and `a.b[i]`; `None` for anything that is not a place.
    pub fn place_root(&self) -> Option<&str> {
        match self {
            Self::Identifier { name, .. } => Some(name),
            Self::Grouping { expression: place, .. }
            | Self::FieldAccess { object: place, .. }
            | Self::Index { target: place, .. } => place.place_root(),
            _ => None,
        }
    }

    /// Whether the place the expression names passes through an element, so
    /// that naming it evaluates an index.
    pub fn is_element_place(&self) -> bool {
        match self {
            Self::Grouping { expression: place, .. } | Self::FieldAccess { object: place, .. } => {
                place.is_element_place()
            }
            Self::Index { target, .. } => target.place_root().is_some(),
            _ => false,
        }
    }

    /// The bindings whose value the evaluation of the expression may change:
    /// those it lends with `ins`, hands over with `dat`, assigns or drops, on
    /// any path. A view of one of them cannot be read afterwards, so no other
    /// name reaches the change.
    pub fn changed_bindings(&self) -> BTreeSet<String> {
        let mut changed = BTreeSet::new();
        expression_changes(self, &mut changed);
        changed
    }

    /// The bindings that the evaluation of the expression may leave without the value that they
    /// have now: those that it changes, and those that it hands over, or a part of them, where no
    /// role is written. A field, a payload, a binding, an assigned place, the caller and the place
    /// that a conditional value goes to take a participant over like that, on any path.
    /// REQ-CG-0038
    pub(crate) fn bindings_not_kept(&self) -> BTreeSet<String> {
        let mut roots = self.changed_bindings();
        self.for_each_node(|node| {
            let taken = taken_over(node).into_iter().filter_map(Expr::place_root);
            roots.extend(taken.map(str::to_owned));
        });
        roots
    }
}

/// The values that `node` itself takes over, or passes on to a place that does.
fn taken_over(node: Node<'_>) -> Vec<&Expr> {
    match node {
        Node::Expression(Expr::StructLit { fields, .. }) => {
            fields.iter().map(|field| &field.value).collect()
        }
        Node::Expression(Expr::Constructor { arguments, .. } | Expr::Call { arguments, .. }) => {
            let taken = arguments.iter().filter(|argument| argument.role != Some(Role::Abs));
            taken.map(|argument| &argument.expression).collect()
        }
        Node::Expression(Expr::Try { expression: value, .. })
        | Node::Expression(Expr::Case { mode: CaseMode::Dat, subject: value, .. }) => vec![value],
        Node::Statement(
            Stmt::OwnerDecl { initializer: value, .. }
            | Stmt::Assignment { value, .. }
            | Stmt::Expression { expression: value, .. }
            | Stmt::Return { value, .. },
        ) => vec![value],
        Node::Branch(CaseBranch { body: CaseBody::Expression(value), .. }) => vec![value],
        _ => Vec::new(),
    }
}

impl BinaryOp {
    /// `&&` and `||`, which evaluate their right operand only when the left
    /// one does not decide.
    pub const fn is_logical(self) -> bool {
        matches!(self, Self::LogicalAnd | Self::LogicalOr)
    }
}

impl Place {
    /// The binding that the place belongs to.
    pub fn root(&self) -> &str {
        match self {
            Self::Binding { name, .. } => name,
            Self::Field { object: place, .. } | Self::Index { target: place, .. } => place.root(),
        }
    }

    /// The indexes of the place, in the order they are evaluated.
    pub fn indexes(&self) -> Vec<&Expr> {
        match self {
            Self::Binding { .. } => Vec::new(),
            Self::Field { object, .. } => object.indexes(),
            Self::Index { target, index, .. } => {
                let mut indexes = target.indexes();
                indexes.push(index);
                indexes
            }
        }
    }

    /// [`Place::indexes`], to be rewritten.
    pub fn indexes_mut(&mut self) -> Vec<&mut Expr> {
        match self {
            Self::Binding { .. } => Vec::new(),
            Self::Field { object, .. } => object.indexes_mut(),
            Self::Index { target, index, .. } => {
                let mut indexes = target.indexes_mut();
                indexes.push(index);
                indexes
            }
        }
    }
}

impl Block {
    /// The span of the first statement of the block that may change the
    /// binding `name` on some path: one that assigns, lends, hands over or
    /// drops it.
    pub fn first_change(&self, name: &str) -> Option<SourceSpan> {
        self.statements.iter().find_map(|statement| {
            let mut changed = BTreeSet::new();
            statement_changes(statement, &mut changed);
            changed.contains(name).then(|| nested_change(statement, name))
        })
    }
}

/// The change of `name` in `statement`, in the block of it that makes the
/// change first.
fn nested_change(statement: &Stmt, name: &str) -> SourceSpan {
    let (blocks, span) = match statement {
        Stmt::If { then_branch, else_branch, span, .. } => {
            let nested = match else_branch {
                Some(IfBranch::Block(block)) => vec![then_branch, block],
                _ => vec![then_branch],
            };
            (nested, *span)
        }
        Stmt::Loop(body) | Stmt::Block(body) => (vec![body], body.span),
        Stmt::ForRange { body, span, .. } | Stmt::ForArray { body, span, .. } => {
            (vec![body], *span)
        }
        Stmt::OwnerDecl { span, .. }
        | Stmt::Assignment { span, .. }
        | Stmt::CompoundAssignment { span, .. }
        | Stmt::Expression { span, .. }
        | Stmt::Return { span, .. }
        | Stmt::Break { span, .. }
        | Stmt::Continue { span, .. }
        | Stmt::Drop { span, .. } => (Vec::new(), *span),
    };
    blocks.into_iter().find_map(|block| block.first_change(name)).unwrap_or(span)
}

fn expression_changes(expression: &Expr, changed: &mut BTreeSet<String>) {
    match expression {
        Expr::Call { arguments, .. } => {
            for argument in arguments {
                argument_changes(argument, changed);
            }
        }
        Expr::Binary { left, right, .. } => {
            expression_changes(left, changed);
            expression_changes(right, changed);
        }
        Expr::If { condition, then_branch, else_branch, .. } => {
            expression_changes(condition, changed);
            block_changes(then_branch, changed);
            branch_changes(else_branch.as_ref(), changed);
        }
        Expr::Case { subject, branches, .. } => {
            expression_changes(subject, changed);
            for branch in branches {
                match &branch.body {
                    CaseBody::Expression(value) => expression_changes(value, changed),
                    CaseBody::Block(block) => block_changes(block, changed),
                }
            }
        }
        _ => {
            for part in expression.evaluated_parts() {
                expression_changes(part, changed);
            }
        }
    }
}

fn argument_changes(argument: &Argument, changed: &mut BTreeSet<String>) {
    if matches!(argument.role, Some(Role::Ins | Role::Dat))
        && let Some(root) = argument.expression.place_root()
    {
        changed.insert(root.to_owned());
    }
    expression_changes(&argument.expression, changed);
}

fn branch_changes(branch: Option<&IfBranch>, changed: &mut BTreeSet<String>) {
    match branch {
        Some(IfBranch::Block(block)) => block_changes(block, changed),
        Some(IfBranch::ElseIf(nested)) => expression_changes(nested, changed),
        None => {}
    }
}

fn block_changes(block: &Block, changed: &mut BTreeSet<String>) {
    for statement in &block.statements {
        statement_changes(statement, changed);
    }
}

fn statement_changes(statement: &Stmt, changed: &mut BTreeSet<String>) {
    match statement {
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            changed.insert(target.root().to_owned());
            for index in target.indexes() {
                expression_changes(index, changed);
            }
            expression_changes(value, changed);
        }
        Stmt::OwnerDecl { initializer: value, .. }
        | Stmt::Expression { expression: value, .. }
        | Stmt::Return { value, .. } => expression_changes(value, changed),
        Stmt::If { condition, then_branch, else_branch, .. } => {
            expression_changes(condition, changed);
            block_changes(then_branch, changed);
            branch_changes(else_branch.as_ref(), changed);
        }
        Stmt::Loop(block) | Stmt::Block(block) => block_changes(block, changed),
        Stmt::ForRange { start, end, body, .. } => {
            expression_changes(start, changed);
            expression_changes(end, changed);
            block_changes(body, changed);
        }
        Stmt::ForArray { collection, body, .. } => {
            expression_changes(collection, changed);
            block_changes(body, changed);
        }
        Stmt::Drop { name, .. } => {
            changed.insert(name.clone());
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
}
