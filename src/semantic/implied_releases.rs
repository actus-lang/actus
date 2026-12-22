//! Writes the `drop` statements that the short form of a conditional means (ADR-0153).
//!
//! REQ-OWN-0112: the short form is the explicit form. The join of the arms records which owner
//! is released at the end of which arm (`ArmRelease`); the statements are written here
//! (`ImpliedRelease`), and the analysis then judges the program that holds them, so every rule
//! of an explicit `drop` holds for them and code generation lowers them like any other
//! statement.

use std::collections::BTreeSet;

use crate::ast::{
    Block, CaseBody, Expr, IfBranch, Node, NodeIds, Program, Rewriting, Stmt, TopLevelDecl,
    VerbDecl,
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
}

/// REQ-OWN-0111, REQ-OWN-0112: writes `drop(name);` for every one of `releases` into the arm
/// of `program` that it names and returns the statements written.
pub(super) fn write_releases(program: &mut Program, short: &ShortForms) -> Vec<WrittenRelease> {
    let mut written = Vec::new();
    let value_tails = &short.value_tails;
    let mut write_in_verb = |verb: &mut VerbDecl| {
        let releases = short
            .releases
            .iter()
            .filter(|release| release.body.name == verb.name && release.body.span == verb.span)
            .collect::<Vec<_>>();
        if !releases.is_empty() {
            let used = used_spans(&verb.body);
            verb.rewrite_body(&mut Writer { releases, value_tails, used, written: &mut written });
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
    written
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
    /// The releases of the arm `arm` of the conditional at `span`, last declared first
    /// (REQ-OWN-0111).
    fn of_arm(&self, span: SourceSpan, arm: usize) -> Vec<ArmRelease> {
        let of_arm = self.releases.iter().rev();
        of_arm
            .filter(|release| release.conditional == span && release.arm == arm)
            .map(|release| (*release).clone())
            .collect()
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

    /// REQ-OWN-0111, REQ-OWN-0112: the `drop` statements of `releases`, in that order, for the
    /// place `place` of the part of the source at `at`. Each gets a span of its own that ends
    /// at `anchor` and is recorded as written.
    fn drops(
        &mut self,
        releases: &[ArmRelease],
        anchor: usize,
        (place, at): (ReleasePlace, SourceSpan),
        ids: &mut NodeIds,
    ) -> Vec<Stmt> {
        let mut statements = Vec::new();
        for release in releases {
            let span = self.fresh_span(anchor);
            let release = ImpliedRelease {
                body: release.body.clone(),
                construct: release.construct,
                conditional: release.conditional,
                arm: release.arm,
                name: release.name.clone(),
                place,
                at,
            };
            statements.push(Stmt::Drop { name: release.name.clone(), span, id: ids.fresh() });
            self.written.push(WrittenRelease { release, span });
        }
        statements
    }

    /// Writes the statements as the last ones of `block`, before the value of the block when it
    /// ends in one (REQ-OWN-0111).
    ///
    /// A block ends in its value when its last statement is an expression that is written
    /// without `;`, or that the analysis found to be the value (REQ-TYPE-0019). An `if`
    /// statement that is the value hands it over through its arms: the statements are written
    /// in each of its arms that stay.
    fn release_in_block(&mut self, block: &mut Block, releases: &[ArmRelease], ids: &mut NodeIds) {
        if releases.is_empty() {
            return;
        }
        let tails = self.value_tails;
        let is_value = |span: SourceSpan| tails.contains(&(span.start, span.end));
        let before_value = match block.statements.last_mut() {
            Some(Stmt::Expression { expression, span, .. }) => {
                span.end == expression.span().end || is_value(expression.span())
            }
            Some(Stmt::If { then_branch, else_branch, span, .. }) if is_value(*span) => {
                return self.release_in_arms(*span, then_branch, else_branch, releases, ids);
            }
            _ => false,
        };
        let at = block.statements.len() - usize::from(before_value);
        let place = if before_value { ReleasePlace::BeforeValue } else { ReleasePlace::EndOfBlock };
        let drops = self.drops(releases, block.span.end, (place, block.span), ids);
        block.statements.splice(at..at, drops);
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
            Some(IfBranch::Block(block)) => self.release_in_block(block, releases, ids),
            Some(IfBranch::ElseIf(nested)) => {
                let Expr::If { then_branch, else_branch, span, .. } = nested.as_mut() else {
                    unreachable!("an `else if` is an `if`")
                };
                self.release_in_arms(*span, then_branch, else_branch, releases, ids);
            }
            None => {
                let place = (ReleasePlace::NewElse, span);
                let statements = self.drops(releases, then_branch.span.end, place, ids);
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
            CaseBody::Block(block) => self.release_in_block(block, releases, ids),
            CaseBody::Expression(written) => {
                let at = written.span();
                let is_value = self.value_tails.contains(&(at.start, at.end));
                let place = if is_value {
                    ReleasePlace::BeforeArmValue
                } else {
                    ReleasePlace::AfterArmExpression
                };
                let mut statements = self.drops(releases, at.end, (place, at), ids);
                let expression = (**written).clone();
                // The statement of an expression in an arm block is the expression and its
                // `;`: a span that ends after the expression, as the parser gives it.
                let mut span = SourceSpan::new(at.start, at.end + 1);
                while !self.used.insert(span) {
                    span = SourceSpan::new(span.start, span.end + 1);
                }
                let statement = Stmt::Expression { expression, span, id: ids.fresh() };
                statements.insert(if is_value { statements.len() } else { 0 }, statement);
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
