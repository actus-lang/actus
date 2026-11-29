//! The conditional values that code generation does not lower correctly yet
//! (bugs #145 and #146, ADR-0133).
//!
//! An `if` or a `case` used as an expression is lowered with real branches
//! only where the expression is the whole value of a statement (`return`,
//! `erg x = ..`, `x = case ..`) or an operand of a binary operator that such a
//! statement hoists. Anywhere else an `if` is lowered as a select that
//! evaluates both branches and drops their statements, and a `case` is not
//! lowered at all. This pass rejects those forms with `E1150`, so that no
//! program that passes `check` is miscompiled or fails in code generation. The
//! accepted forms are listed in ADR-0133; the pass rejects nothing else.
//!
//! Every restriction here is temporary: each names the change that lifts it
//! (`ConditionalLift`), and the message says "yet" while it does.

use std::collections::HashSet;

use crate::ast::{
    Argument, BinaryOp, Block, CaseBody, Expr, IfBranch, Place, Program, Stmt, TopLevelDecl,
    UnaryOp, VerbDecl,
};
use crate::lexer::SourceSpan;

use super::branch_writes::{outer_scalar_write, path_ends};
use super::errors::{
    ConditionalConstruct, ConditionalLift, ConditionalValueCause, ConditionalValueError,
};

/// Where an expression stands, as far as the lowering of a conditional value
/// is concerned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ValuePlace {
    /// The whole value of a `return`.
    Return,
    /// An expression statement: a `case` there has statements for arms.
    Statement,
    /// The whole value of a binding, an assignment or an expression statement,
    /// or an operand that the statement hoists: lowered with real branches.
    Hoisted,
    /// An argument, an operand of a unary operator, a field, an index or any
    /// other nested expression: lowered as a select.
    Nested,
    /// The value of `x = ..`: an `if` is lowered as a select there.
    Assigned,
    /// A condition or an operand of `&&` or `||` in one.
    Condition,
    /// The value of a branch of another conditional; `returned` holds when
    /// that conditional is the value of a `return`, and `in_if` when the
    /// parent is an `if`.
    Tail { returned: bool, in_if: bool },
}

/// The first conditional value of `program` that code generation does not
/// lower correctly yet, with its source span.
/// REQ-DIAG-0007: such a conditional is rejected with `E1150`.
pub(super) fn misplaced_conditional_value(
    program: &Program,
) -> Option<(SourceSpan, ConditionalValueError)> {
    let scalar_results = scalar_result_verbs(program);
    let mut found = None;
    for declaration in &program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => {
                found = found.or_else(|| verb_conditional(verb, &scalar_results))
            }
            TopLevelDecl::Perform(perform) => {
                for method in &perform.methods {
                    found = found.or_else(|| verb_conditional(method, &scalar_results));
                }
            }
            _ => {}
        }
        if found.is_some() {
            break;
        }
    }
    found
}

/// The names of the verbs that return a scalar, to type `erg x = verb(..)`.
fn scalar_result_verbs(program: &Program) -> HashSet<String> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) => Some(verb),
            _ => None,
        })
        .filter(|verb| verb.return_type.as_ref().is_some_and(|ty| is_scalar_type(&ty.ty.name)))
        .map(|verb| verb.name.clone())
        .collect()
}

fn is_scalar_type(name: &str) -> bool {
    matches!(name, "Int" | "Bool")
        || matches!(
            crate::ast::primitive_type(name),
            Some(
                crate::ast::PrimitiveType::Integer { .. } | crate::ast::PrimitiveType::Float { .. }
            )
        )
}

fn verb_conditional(
    verb: &VerbDecl,
    scalar_results: &HashSet<String>,
) -> Option<(SourceSpan, ConditionalValueError)> {
    let scalars = verb
        .params
        .iter()
        .filter(|param| is_scalar_type(&param.ty.name))
        .map(|param| param.name.clone())
        .collect();
    Checker { scalars, scalar_results }.block(&verb.body)
}

/// Walks the statements of one verb in order; `scalars` holds the scalar
/// bindings declared so far.
struct Checker<'a> {
    scalars: HashSet<String>,
    scalar_results: &'a HashSet<String>,
}

type Found = Option<(SourceSpan, ConditionalValueError)>;

impl Checker<'_> {
    fn block(&mut self, block: &Block) -> Found {
        block.statements.iter().find_map(|statement| self.statement(statement))
    }

    fn statement(&mut self, statement: &Stmt) -> Found {
        match statement {
            Stmt::OwnerDecl { name, ty, initializer, .. } => {
                let found = self.value(initializer, ValuePlace::Hoisted);
                if self.is_scalar_initializer(ty.as_deref(), initializer) {
                    self.scalars.insert(name.clone());
                }
                found
            }
            Stmt::Assignment { target, value, .. } => {
                self.place(target).or_else(|| self.value(value, ValuePlace::Assigned))
            }
            Stmt::CompoundAssignment { target, value, .. } => {
                self.place(target).or_else(|| self.value(value, ValuePlace::Nested))
            }
            Stmt::Expression { expression, .. } => self.value(expression, ValuePlace::Statement),
            Stmt::Return { value: Some(value), .. } => self.value(value, ValuePlace::Return),
            Stmt::If { condition, then_branch, else_branch, .. } => self
                .value(condition, ValuePlace::Condition)
                .or_else(|| self.block(then_branch))
                .or_else(|| self.else_branch(else_branch.as_ref())),
            Stmt::Loop(body) | Stmt::Block(body) => self.block(body),
            Stmt::ForRange { start, end, body, .. } => self
                .value(start, ValuePlace::Nested)
                .or_else(|| self.value(end, ValuePlace::Nested))
                .or_else(|| self.block(body)),
            Stmt::ForArray { collection, body, .. } => {
                self.value(collection, ValuePlace::Nested).or_else(|| self.block(body))
            }
            Stmt::Return { value: None, .. }
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Drop { .. } => None,
        }
    }

    fn else_branch(&mut self, branch: Option<&IfBranch>) -> Found {
        match branch {
            None => None,
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(nested)) => match nested.as_ref() {
                Expr::If { condition, then_branch, else_branch, .. } => self
                    .value(condition, ValuePlace::Condition)
                    .or_else(|| self.block(then_branch))
                    .or_else(|| self.else_branch(else_branch.as_ref())),
                other => self.value(other, ValuePlace::Condition),
            },
        }
    }

    /// The index expressions of an assigned place are nested expressions.
    fn place(&mut self, target: &Place) -> Found {
        match target {
            Place::Binding { .. } => None,
            Place::Field { object, .. } => self.place(object),
            Place::Index { target, index, .. } => {
                self.place(target).or_else(|| self.value(index, ValuePlace::Nested))
            }
        }
    }

    /// Whether a binding declared with `ty` and `initializer` holds a scalar.
    fn is_scalar_initializer(&self, ty: Option<&str>, initializer: &Expr) -> bool {
        match (ty, initializer) {
            (Some(name), _) => is_scalar_type(name),
            (None, Expr::Integer { .. } | Expr::BoolLiteral { .. } | Expr::FloatLiteral { .. }) => {
                true
            }
            (None, Expr::Identifier { name, .. }) => self.scalars.contains(name),
            (None, Expr::Call { callee, .. }) => self.scalar_results.contains(callee),
            (None, Expr::Cast { target, .. }) => is_scalar_type(&target.name),
            (None, Expr::Grouping { expression, .. } | Expr::Unary { expression, .. }) => {
                self.is_scalar_initializer(None, expression)
            }
            (None, Expr::Binary { left, right, .. }) => {
                self.is_scalar_initializer(None, left) || self.is_scalar_initializer(None, right)
            }
            _ => false,
        }
    }

    /// A conditional value of `expression`, which stands in `place`.
    fn value(&mut self, expression: &Expr, place: ValuePlace) -> Found {
        match expression {
            Expr::If { .. } | Expr::Case { .. } => self.conditional(expression, place),
            Expr::Grouping { expression, .. } => {
                let inner = if is_root(place) { ValuePlace::Hoisted } else { place };
                self.value(expression, inner)
            }
            Expr::Binary { left, operator, right, .. } => {
                let inner = operand_place(place, *operator);
                self.value(left, inner).or_else(|| self.value(right, inner))
            }
            _ => self.nested_expressions(expression),
        }
    }

    /// The sub-expressions of an expression that is lowered as a plain
    /// expression: a conditional among them is a nested one.
    fn nested_expressions(&mut self, expression: &Expr) -> Found {
        match expression {
            Expr::Unary { expression, .. }
            | Expr::Cast { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. }
            | Expr::BufferLiteral { length: expression, .. } => {
                self.value(expression, ValuePlace::Nested)
            }
            Expr::Call { arguments, .. } => self.arguments(arguments),
            Expr::MethodCall { receiver, arguments, .. } => {
                self.value(receiver, ValuePlace::Nested).or_else(|| self.arguments(arguments))
            }
            Expr::StructLit { fields, .. } => {
                fields.iter().find_map(|field| self.value(&field.value, ValuePlace::Nested))
            }
            Expr::FieldAccess { object, .. } => self.value(object, ValuePlace::Nested),
            Expr::Index { target, index, .. } => self
                .value(target, ValuePlace::Nested)
                .or_else(|| self.value(index, ValuePlace::Nested)),
            _ => None,
        }
    }

    fn arguments(&mut self, arguments: &[Argument]) -> Found {
        arguments.iter().find_map(|argument| self.value(&argument.expression, ValuePlace::Nested))
    }
}

/// Whether a statement lowers a conditional that is its whole value with real
/// branches, and hoists the conditionals among its operands.
fn is_root(place: ValuePlace) -> bool {
    matches!(place, ValuePlace::Return | ValuePlace::Hoisted | ValuePlace::Statement)
}

/// The place of an operand of a binary `operator` standing in `place`. A
/// statement hoists the conditionals among the operands of arithmetic and
/// comparisons; `&&` and `||` in a condition keep their operands in place.
fn operand_place(place: ValuePlace, operator: BinaryOp) -> ValuePlace {
    let logical = matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr);
    match place {
        ValuePlace::Return | ValuePlace::Statement | ValuePlace::Hoisted | ValuePlace::Assigned => {
            ValuePlace::Hoisted
        }
        ValuePlace::Condition if !logical => ValuePlace::Hoisted,
        other => other,
    }
}

/// One branch of a conditional value: the statements before its value, its
/// value and whether it ends the verb or the loop instead of producing one.
struct Branch<'a> {
    statements: &'a [Stmt],
    tail: Option<&'a Expr>,
    diverges: bool,
}

fn split_block(block: &Block) -> Branch<'_> {
    match block.statements.split_last() {
        Some((last, _)) if path_ends(last) => {
            Branch { statements: &block.statements, tail: None, diverges: true }
        }
        Some((Stmt::Expression { expression, .. }, before)) => {
            Branch { statements: before, tail: Some(expression), diverges: false }
        }
        _ => Branch { statements: &block.statements, tail: None, diverges: false },
    }
}

/// The branches of an `if` value, following its `else if` chain, and the
/// conditions of the `else if`s.
fn if_branches<'a>(expression: &'a Expr) -> (Vec<Branch<'a>>, Vec<&'a Expr>) {
    let mut branches = Vec::new();
    let mut conditions = Vec::new();
    let mut current = Some(expression);
    while let Some(Expr::If { condition, then_branch, else_branch, .. }) = current {
        if !conditions.is_empty() || !branches.is_empty() {
            conditions.push(condition.as_ref());
        }
        branches.push(split_block(then_branch));
        current = match else_branch {
            Some(IfBranch::Block(block)) => {
                branches.push(split_block(block));
                None
            }
            Some(IfBranch::ElseIf(nested)) => Some(nested.as_ref()),
            None => None,
        };
    }
    (branches, conditions)
}

fn case_branches(branches: &[crate::ast::CaseBranch]) -> Vec<Branch<'_>> {
    branches
        .iter()
        .map(|branch| match &branch.body {
            CaseBody::Expression(value) => {
                Branch { statements: &[], tail: Some(value.as_ref()), diverges: false }
            }
            CaseBody::Block(block) => split_block(block),
        })
        .collect()
}

/// A literal or the read of a binding: evaluating it eagerly is harmless.
fn is_harmless(expression: &Expr) -> bool {
    match expression {
        Expr::Identifier { .. }
        | Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => true,
        Expr::Grouping { expression, .. } => is_harmless(expression),
        Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
            matches!(expression.as_ref(), Expr::Integer { .. } | Expr::FloatLiteral { .. })
        }
        Expr::Unary { operator: UnaryOp::LogicalNot, expression, .. } => is_harmless(expression),
        _ => false,
    }
}

impl Checker<'_> {
    /// The conditional `expression` standing in `place`: its own restriction
    /// first, then the values inside it.
    fn conditional(&mut self, expression: &Expr, place: ValuePlace) -> Found {
        let (construct, branches, conditions) = match expression {
            Expr::If { .. } => {
                let (branches, conditions) = if_branches(expression);
                (ConditionalConstruct::If, branches, conditions)
            }
            Expr::Case { branches, .. } => {
                (ConditionalConstruct::Case, case_branches(branches), Vec::new())
            }
            _ => return None,
        };
        let span = expression_span(expression);
        if let Some(error) = self.restriction(construct, &branches, place) {
            return Some((span, error));
        }
        let head = match expression {
            Expr::If { condition, .. } => self.value(condition, ValuePlace::Condition),
            Expr::Case { subject, .. } => {
                self.value(subject, if is_root(place) { ValuePlace::Hoisted } else { place })
            }
            _ => None,
        };
        let tail_place = tail_place(place, construct);
        head.or_else(|| conditions.iter().find_map(|c| self.value(c, ValuePlace::Condition)))
            .or_else(|| {
                branches.iter().find_map(|branch| {
                    branch
                        .statements
                        .iter()
                        .find_map(|statement| self.statement(statement))
                        .or_else(|| branch.tail.and_then(|tail| self.value(tail, tail_place)))
                })
            })
    }

    /// REQ-DIAG-0008, REQ-DIAG-0009, REQ-DIAG-0010: the restriction that
    /// applies to a conditional with `branches` standing in `place`, if any.
    fn restriction(
        &self,
        construct: ConditionalConstruct,
        branches: &[Branch<'_>],
        place: ValuePlace,
    ) -> Option<ConditionalValueError> {
        if place == ValuePlace::Statement {
            return None;
        }
        let position = |text, lifted_by| ConditionalValueError {
            construct,
            cause: ConditionalValueCause::Position(text),
            lifted_by: Some(lifted_by),
        };
        let lowered_as_select = position_text(place);
        match (construct, lowered_as_select) {
            (ConditionalConstruct::Case, Some(text)) if case_is_unsupported(place) => {
                return Some(position(text, ConditionalLift::BranchingLowering));
            }
            (ConditionalConstruct::If, Some(text)) if needs_branching(branches) => {
                return Some(position(text, ConditionalLift::BranchingLowering));
            }
            _ => {}
        }
        if construct == ConditionalConstruct::If {
            return self.branch_write(branches, place);
        }
        None
    }

    /// REQ-DIAG-0010: a branch of an `if` value that writes a scalar binding
    /// declared outside it. A plain assignment is accepted in a `return`.
    fn branch_write(
        &self,
        branches: &[Branch<'_>],
        place: ValuePlace,
    ) -> Option<ConditionalValueError> {
        let returned =
            matches!(place, ValuePlace::Return | ValuePlace::Tail { returned: true, .. });
        let binding = branches
            .iter()
            .filter(|branch| !branch.diverges)
            .find_map(|branch| outer_scalar_write(branch.statements, &self.scalars, returned))?;
        Some(ConditionalValueError {
            construct: ConditionalConstruct::If,
            cause: ConditionalValueCause::BranchWrite { binding },
            lifted_by: Some(ConditionalLift::BranchMerging),
        })
    }
}

/// Whether code generation lowers no `case` value in `place`: a nested
/// expression, or the value of a branch of an `if`.
fn case_is_unsupported(place: ValuePlace) -> bool {
    matches!(place, ValuePlace::Nested | ValuePlace::Tail { returned: false, in_if: true })
}

/// The description of a place whose conditional is lowered as a select or not
/// at all, or `None` for a place that branches.
fn position_text(place: ValuePlace) -> Option<&'static str> {
    match place {
        ValuePlace::Nested => Some("an argument or another nested expression"),
        ValuePlace::Assigned => Some("the value of an assignment"),
        ValuePlace::Condition => Some("a condition"),
        ValuePlace::Tail { returned: false, .. } => Some("the value of another conditional"),
        _ => None,
    }
}

/// Whether the branches of an `if` need real branching: a statement before a
/// value, or a value that is more than a literal or a binding read.
fn needs_branching(branches: &[Branch<'_>]) -> bool {
    branches.iter().any(|branch| {
        (!branch.diverges && !branch.statements.is_empty())
            || branch.tail.is_some_and(|tail| !is_harmless(tail))
    })
}

fn tail_place(place: ValuePlace, construct: ConditionalConstruct) -> ValuePlace {
    match place {
        ValuePlace::Statement => ValuePlace::Statement,
        ValuePlace::Return | ValuePlace::Tail { returned: true, .. } => {
            ValuePlace::Tail { returned: true, in_if: construct == ConditionalConstruct::If }
        }
        _ => ValuePlace::Tail { returned: false, in_if: construct == ConditionalConstruct::If },
    }
}

fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::If { span, .. } | Expr::Case { span, .. } => *span,
        _ => SourceSpan::new(0, 0),
    }
}
