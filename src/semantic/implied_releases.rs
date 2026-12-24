//! Writes the `drop` statements that the short form of a conditional means (ADR-0153).
//!
//! REQ-OWN-0112: the short form is the explicit form. The join of the arms records which owner
//! is released at the end of which arm (`ArmRelease`); the statements are written here
//! (`ImpliedRelease`), and the analysis then judges the program that holds them, so every rule
//! of an explicit `drop` holds for them and code generation lowers them like any other
//! statement.

use std::collections::BTreeSet;

use crate::ast::{
    BindingOrigin, Block, CaseBody, Expr, IfBranch, Node, NodeIds, Program, Rewriting, Stmt,
    TopLevelDecl, VerbDecl,
};
use crate::lexer::SourceSpan;

use super::errors::{BranchReleaseFault, Conditional, SemanticError, SemanticErrorKind};
use super::model::{ImpliedRelease, ReleasePlace, VerbBody};

/// The spans of the expressions, and of the `if` statements, that the analysis found to be the
/// value of the block they end (REQ-TYPE-0019).
pub(super) type ValueTails = BTreeSet<(usize, usize)>;

/// A release that the join of the arms of a conditional asks for (REQ-OWN-0111): the owner
/// `name` is released where the arm `arm` of the conditional at `conditional` ends.
#[derive(Clone, Debug)]
pub(super) struct ArmRelease {
    /// The body that holds the conditional.
    pub(super) body: VerbBody,
    pub(super) construct: Conditional,
    pub(super) conditional: SourceSpan,
    /// Of an `if`, `0` is the block after the condition and `1` the `else` part, written or
    /// not; of a `case`, the position of the arm.
    pub(super) arm: usize,
    pub(super) name: String,
    /// The place of the owner in the order of the declarations of the program.
    pub(super) declared: usize,
}

/// What an analysis found of the short forms of a program, also when it rejected the program:
/// the releases that are not written yet, and the value tails that say where they stand.
#[derive(Default)]
pub(super) struct ShortForms {
    pub(super) releases: Vec<ArmRelease>,
    pub(super) value_tails: ValueTails,
}

/// A `drop` statement that was written for `release`, with the span it was given.
#[derive(Clone, Debug)]
pub(super) struct WrittenRelease {
    pub(super) release: ImpliedRelease,
    pub(super) span: SourceSpan,
    /// [`ArmRelease::declared`] of the owner.
    declared: usize,
}

/// REQ-OWN-0111, REQ-OWN-0112: writes `drop(name);` for every one of `releases` into the arm
/// of `program` that it names and adds the statements to `written`, which holds the ones that
/// were written before.
///
/// The program was normalized, and the statements stand where the program as it is written says:
/// what the normalization made of an arm is seen as the arm (`split_else_if`, `bare_arm`,
/// `value_start`).
pub(super) fn write_releases(
    program: &mut Program,
    short: &ShortForms,
    written: &mut Vec<WrittenRelease>,
) {
    let value_tails = &short.value_tails;
    let mut write_in_verb = |verb: &mut VerbDecl| {
        let releases = short
            .releases
            .iter()
            .filter(|release| release.body.name == verb.name && release.body.span == verb.span)
            .collect::<Vec<_>>();
        if !releases.is_empty() {
            let used = used_spans(&verb.body);
            verb.rewrite_body(&mut Writer { releases, value_tails, used, written: &mut *written });
        }
    };
    for declaration in &mut program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => write_in_verb(verb),
            TopLevelDecl::Perform(perform) => {
                perform.methods.iter_mut().for_each(&mut write_in_verb)
            }
            _ => {}
        }
    }
}

/// The `else if` that the block `block` of an `else` part is: the normalization makes a block
/// of an `else if` that holds a `?`, with the span of its `if`, and binds what the condition
/// makes in front of the `if`. A block that the program wrote has braces around its statements.
/// REQ-OWN-0111, REQ-CLEAN-0049
fn split_else_if(block: &mut Block) -> Option<&mut Stmt> {
    let of_block = block.span;
    block.statements.last_mut().filter(|last| match last {
        Stmt::If { span, .. } => *span == of_block,
        Stmt::Expression { expression: expression @ Expr::If { .. }, .. } => {
            expression.span() == of_block
        }
        _ => false,
    })
}

/// The `if` statement with a `?` that the block `block` of an arm of a `case` ends in: the
/// normalization writes it as the value it is, which it binds when an arm of it is a `?`. Any
/// other expression that ends such a block has its `;`.
/// REQ-OWN-0111, REQ-CLEAN-0096
fn written_if(block: &mut Block) -> Option<&mut Expr> {
    if bare_arm(block) {
        return None;
    }
    let mut last = block.statements.iter_mut().rev();
    let Some(Stmt::Expression { expression, span, .. }) = last.next() else { return None };
    let of_if = |value: &Expr| matches!(value, Expr::If { span: of_if, .. } if of_if == span);
    if of_if(expression) {
        return Some(expression);
    }
    match last.next() {
        Some(Stmt::OwnerDecl { origin: BindingOrigin::Analysis, initializer, .. })
            if of_if(initializer) =>
        {
            Some(initializer)
        }
        _ => None,
    }
}

/// Whether the normalization made the block `block` of an arm of a `case` that is written as
/// one expression: it has the span of the expression.
/// REQ-OWN-0111, REQ-CLEAN-0048
fn bare_arm(block: &Block) -> bool {
    let is_arm = |statement: &Stmt| matches!(statement, Stmt::Expression { expression, .. } if expression.span() == block.span);
    block.statements.iter().any(is_arm)
}

/// Where the value that the statements `statements` end in begins: what the normalization binds
/// of a value, a `?` or a part that it makes before one that leaves, stands in front of the
/// statement of the value and belongs to it. REQ-OWN-0112: a release before the value is a
/// release before all of it.
fn value_start(statements: &[Stmt]) -> usize {
    let made = |statement: &&Stmt| {
        matches!(statement, Stmt::OwnerDecl { origin: BindingOrigin::Analysis, .. })
    };
    let value = statements.len() - 1;
    value - statements[..value].iter().rev().take_while(made).count()
}

/// The spans of the nodes of `body` that a fact of the analysis is looked up by (REQ-CG-0044).
fn used_spans(body: &Block) -> BTreeSet<SourceSpan> {
    let mut used = BTreeSet::new();
    body.for_each_node(|node| {
        let span = match node {
            Node::Block(block) => Some(block.span),
            Node::Expression(expression) => Some(expression.span()),
            Node::Branch(branch) => Some(branch.span),
            Node::Place(place) => Some(place.span()),
            Node::Statement(
                Stmt::Drop { span, .. }
                | Stmt::If { span, .. }
                | Stmt::Assignment { span, .. }
                | Stmt::CompoundAssignment { span, .. }
                | Stmt::Expression { span, .. },
            ) => Some(*span),
            _ => None,
        };
        used.extend(span);
    });
    used
}

struct Writer<'a> {
    /// The releases of the body being rewritten, in the order they were recorded: for one arm,
    /// first declared first.
    releases: Vec<&'a ArmRelease>,
    value_tails: &'a ValueTails,
    used: BTreeSet<SourceSpan>,
    written: &'a mut Vec<WrittenRelease>,
}

impl Writer<'_> {
    /// The releases of the arm `arm` of the conditional at `span`.
    fn of_arm(&self, span: SourceSpan, arm: usize) -> Vec<ArmRelease> {
        let of_arm = self.releases.iter();
        of_arm
            .filter(|release| release.conditional == span && release.arm == arm)
            .map(|release| (*release).clone())
            .collect()
    }

    /// Where in `statements`, before `end`, a release of the owner declared at `declared`
    /// stands: several owners that are released in one arm are released last declared first,
    /// whichever conditional around the arm asks for each of them. The statements that were
    /// written there already are the ones directly before `end`.
    /// REQ-OWN-0111
    fn place_among(&self, statements: &[Stmt], end: usize, declared: usize) -> usize {
        let declared_at = |statement: &Stmt| match statement {
            Stmt::Drop { span, .. } => {
                self.written.iter().find(|entry| entry.span == *span).map(|entry| entry.declared)
            }
            _ => None,
        };
        let earlier = statements[..end].iter().rev();
        end - earlier.take_while(|one| declared_at(one).is_some_and(|at| at < declared)).count()
    }

    /// A span that no place of the body has (REQ-CG-0044): the shortest unused one that ends at
    /// `anchor`, or when every one of them is taken, that begins at the start of the source.
    fn fresh_span(&mut self, anchor: usize) -> SourceSpan {
        let mut length = 0;
        loop {
            let span = match anchor.checked_sub(length) {
                Some(start) => SourceSpan::new(start, anchor),
                None => SourceSpan::new(0, length),
            };
            if self.used.insert(span) {
                return span;
            }
            length += 1;
        }
    }

    /// The span of the statement of the expression at `expression`, which is written at
    /// `statement`: it ends after the expression, as the parser gives it for an expression and
    /// its `;`. An arm that is one expression has no `;` of its own.
    fn terminated(&mut self, expression: SourceSpan, statement: SourceSpan) -> SourceSpan {
        if statement.end > expression.end {
            return statement;
        }
        let mut span = SourceSpan::new(expression.start, expression.end + 1);
        while !self.used.insert(span) {
            span = SourceSpan::new(span.start, span.end + 1);
        }
        span
    }

    /// REQ-OWN-0111, REQ-OWN-0112: writes the `drop` statements of `releases` into `statements`
    /// before the one at `end`, for the place `place` of the part of the source at `at`. Each gets
    /// a span of its own that ends at `anchor` and is recorded as written.
    fn write(
        &mut self,
        statements: &mut Vec<Stmt>,
        releases: &[ArmRelease],
        (mut end, anchor): (usize, usize),
        (place, at): (ReleasePlace, SourceSpan),
        ids: &mut NodeIds,
    ) {
        for release in releases {
            let span = self.fresh_span(anchor);
            let position = self.place_among(statements, end, release.declared);
            let statement = Stmt::Drop { name: release.name.clone(), span, id: ids.fresh() };
            statements.insert(position, statement);
            end += 1;
            let written = ImpliedRelease {
                body: release.body.clone(),
                construct: release.construct,
                conditional: release.conditional,
                arm: release.arm,
                name: release.name.clone(),
                place,
                at,
            };
            let declared = release.declared;
            self.written.push(WrittenRelease { release: written, span, declared });
        }
    }

    /// Writes the statements as the last ones of the block `block` of an `if`, before the value
    /// of the block when it ends in one (REQ-OWN-0111).
    ///
    /// A block ends in its value when its last statement is an expression that is written
    /// without `;`, or that the analysis found to be the value (REQ-TYPE-0019).
    fn release_in_block(&mut self, block: &mut Block, releases: &[ArmRelease], ids: &mut NodeIds) {
        let without_terminator = matches!(block.statements.last(),
            Some(Stmt::Expression { expression, span, .. }) if span.end == expression.span().end);
        self.release_before_value(block, without_terminator, releases, ids);
    }

    /// Writes the statements into `block`, which ends in its value when `ends_in_value` holds or
    /// the analysis found it. An `if` statement that is the value hands it over through its
    /// arms: the statements are written in each of its arms that stay.
    /// REQ-OWN-0111
    fn release_before_value(
        &mut self,
        block: &mut Block,
        ends_in_value: bool,
        releases: &[ArmRelease],
        ids: &mut NodeIds,
    ) {
        if releases.is_empty() {
            return;
        }
        let tails = self.value_tails;
        let is_value = |span: SourceSpan| tails.contains(&(span.start, span.end));
        let before_value = match block.statements.last_mut() {
            Some(Stmt::Expression { expression, .. }) => {
                ends_in_value || is_value(expression.span())
            }
            Some(Stmt::If { then_branch, else_branch, span, .. }) if is_value(*span) => {
                return self.release_in_arms(*span, then_branch, else_branch, releases, ids);
            }
            _ => false,
        };
        let place = match (bare_arm(block), before_value) {
            (true, true) => ReleasePlace::BeforeArmValue,
            (true, false) => ReleasePlace::AfterArmExpression,
            (false, true) => ReleasePlace::BeforeValue,
            (false, false) => ReleasePlace::EndOfBlock,
        };
        let statements = &mut block.statements;
        if let (false, Some(Stmt::Expression { expression, span, .. })) =
            (before_value, statements.last_mut())
        {
            *span = self.terminated(expression.span(), *span);
        }
        let end = if before_value { value_start(statements) } else { statements.len() };
        self.write(statements, releases, (end, block.span.end), (place, block.span), ids);
    }

    /// Writes the statements into each arm that stays of the `if` at `span` (REQ-OWN-0111):
    /// the block after its condition and its `else` part.
    fn release_in_arms(
        &mut self,
        span: SourceSpan,
        then_branch: &mut Block,
        else_branch: &mut Option<IfBranch>,
        releases: &[ArmRelease],
        ids: &mut NodeIds,
    ) {
        if !then_branch.always_leaves() {
            self.release_in_block(then_branch, releases, ids);
        }
        self.release_in_else(span, then_branch, else_branch, releases, ids);
    }

    /// Writes the statements into the `else` part of the `if` at `span`, whose block after the
    /// condition is `then_branch` (REQ-OWN-0111): its block, each arm that stays of the
    /// `else if` it is, or the `else` arm that the `if` lacks, which holds only the statements.
    fn release_in_else(
        &mut self,
        span: SourceSpan,
        then_branch: &Block,
        else_branch: &mut Option<IfBranch>,
        releases: &[ArmRelease],
        ids: &mut NodeIds,
    ) {
        if releases.is_empty() {
            return;
        }
        match else_branch {
            Some(branch) if branch.always_leaves() => {}
            Some(IfBranch::Block(block)) => match split_else_if(block) {
                Some(
                    Stmt::If { then_branch, else_branch, span, .. }
                    | Stmt::Expression {
                        expression: Expr::If { then_branch, else_branch, span, .. },
                        ..
                    },
                ) => self.release_in_arms(*span, then_branch, else_branch, releases, ids),
                _ => self.release_in_block(block, releases, ids),
            },
            Some(IfBranch::ElseIf(nested)) => {
                let Expr::If { then_branch, else_branch, span, .. } = nested.as_mut() else {
                    unreachable!("an `else if` is an `if`")
                };
                self.release_in_arms(*span, then_branch, else_branch, releases, ids);
            }
            None => {
                let (place, mut statements) = ((ReleasePlace::NewElse, span), Vec::new());
                self.write(&mut statements, releases, (0, then_branch.span.end), place, ids);
                let span = self.fresh_span(then_branch.span.end);
                *else_branch = Some(IfBranch::Block(Block { statements, span, id: ids.fresh() }));
            }
        }
    }

    /// REQ-OWN-0111: writes the statements of the `if` at `span` into its two arms: those of
    /// the arm `0` into the block after the condition, those of the arm `1` into the `else`
    /// part, written or not.
    fn release_in_if(
        &mut self,
        span: SourceSpan,
        then_branch: &mut Block,
        else_branch: &mut Option<IfBranch>,
        ids: &mut NodeIds,
    ) {
        let (of_then, of_else) = (self.of_arm(span, 0), self.of_arm(span, 1));
        self.release_in_block(then_branch, &of_then, ids);
        self.release_in_else(span, then_branch, else_branch, &of_else, ids);
    }

    /// Writes the statements into the arm `body` of a `case`. An arm written as one expression
    /// becomes a block: the statements and then that expression when it is the value of the
    /// arm, the expression and then the statements when the `case` is a statement, whose arms
    /// yield nothing (REQ-OWN-0111).
    fn release_in_arm(&mut self, body: &mut CaseBody, releases: &[ArmRelease], ids: &mut NodeIds) {
        if releases.is_empty() {
            return;
        }
        match body {
            CaseBody::Block(block) => match written_if(block) {
                Some(Expr::If { then_branch, else_branch, span, .. }) => {
                    self.release_in_arms(*span, then_branch, else_branch, releases, ids);
                }
                _ => self.release_before_value(block, false, releases, ids),
            },
            CaseBody::Expression(written) => {
                let at = written.span();
                let is_value = self.value_tails.contains(&(at.start, at.end));
                let place = if is_value {
                    ReleasePlace::BeforeArmValue
                } else {
                    ReleasePlace::AfterArmExpression
                };
                let expression = (**written).clone();
                let span = self.terminated(at, at);
                let statement = Stmt::Expression { expression, span, id: ids.fresh() };
                let mut statements = vec![statement];
                let end = usize::from(!is_value);
                self.write(&mut statements, releases, (end, at.end), (place, at), ids);
                let span = self.fresh_span(at.end);
                *body = CaseBody::Block(Block { statements, span, id: ids.fresh() });
            }
        }
    }
}

impl Rewriting for Writer<'_> {
    fn statement(&mut self, statement: &mut Stmt, ids: &mut NodeIds) {
        if let Stmt::If { then_branch, else_branch, span, .. } = statement {
            self.release_in_if(*span, then_branch, else_branch, ids);
        }
    }

    fn expression(&mut self, expression: &mut Expr, ids: &mut NodeIds) {
        match expression {
            Expr::If { then_branch, else_branch, span, .. } => {
                self.release_in_if(*span, then_branch, else_branch, ids);
            }
            Expr::Case { branches, span, .. } => {
                for (arm, branch) in branches.iter_mut().enumerate() {
                    let releases = self.of_arm(*span, arm);
                    self.release_in_arm(&mut branch.body, &releases, ids);
                }
            }
            _ => {}
        }
    }
}

/// REQ-OWN-0113: the fault of a program that the analysis accepted before it wrote `written`
/// and rejects with `error` afterwards: a `drop` that the short form means is not allowed where
/// it stands. The fault is reported at the conditional, with the reason of the rejected `drop`.
pub(super) fn rejected_release(error: SemanticError, written: &[WrittenRelease]) -> SemanticError {
    let named = match &error.kind {
        SemanticErrorKind::UseAfterDrop { name } | SemanticErrorKind::DoubleDrop { name } => {
            Some(name.as_str())
        }
        _ => None,
    };
    let holds = |entry: &&WrittenRelease| {
        let conditional = entry.release.conditional;
        conditional.start <= error.span.start && error.span.end <= conditional.end
    };
    let width =
        |entry: &&WrittenRelease| entry.release.conditional.end - entry.release.conditional.start;
    let at_statement = written.iter().find(|entry| entry.span == error.span);
    let by_name = || {
        let named = written.iter().filter(|entry| Some(entry.release.name.as_str()) == named);
        named.filter(holds).min_by_key(width)
    };
    let innermost = || written.iter().filter(holds).min_by_key(width);
    let Some(entry) = at_statement.or_else(by_name).or_else(innermost).or(written.first()) else {
        return error;
    };
    let fault = BranchReleaseFault::Rejected {
        name: entry.release.name.clone(),
        construct: entry.release.construct,
        place: entry.release.place,
        reason: Box::new(error.kind),
    };
    SemanticError { kind: SemanticErrorKind::BranchRelease(fault), span: entry.release.conditional }
}
