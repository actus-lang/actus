//! What the analysis finds at a place of a verb, a later phase looks up by the
//! span of the place: the exits of a scope, a `return` or a `?`, the release
//! at an assignment or a drop, the type and the views of a conditional, the
//! signature of a call. A rewriting that made two such places of one span
//! would let one answer stand for both, so the places of a body are checked
//! to be distinct after every rewriting (REQ-CG-0044).

use std::collections::BTreeSet;

use crate::ast::{
    Block, CaseBody, CaseBranch, Expr, IfBranch, Program, Stmt, TopLevelDecl, VerbDecl,
};
use crate::lexer::SourceSpan;

use super::calls::shapes::expression_span;

/// What is looked up at a place.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
enum Found {
    Scope,
    Exit,
    Change,
    Conditional,
    Call,
}

/// REQ-CG-0044: stops the compiler when two places of a body of `program` cannot be told apart.
pub(super) fn assert_distinct_places(program: &Program) {
    for declaration in &program.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => check_body(verb),
            TopLevelDecl::Perform(perform) => perform.methods.iter().for_each(check_body),
            _ => {}
        }
    }
}

fn check_body(verb: &VerbDecl) {
    let mut places = Places { verb: &verb.name, found: BTreeSet::new() };
    places.block(&verb.body);
}

struct Places<'a> {
    verb: &'a str,
    found: BTreeSet<(Found, SourceSpan)>,
}

impl Places<'_> {
    fn note(&mut self, found: Found, span: SourceSpan) {
        assert!(
            self.found.insert((found, span)),
            "internal compiler error: two places of `{}` are one {found:?} at {span:?}",
            self.verb
        );
    }

    fn block(&mut self, block: &Block) {
        self.note(Found::Scope, block.span);
        block.statements.iter().for_each(|statement| self.statement(statement));
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::OwnerDecl { initializer: value, .. }
            | Stmt::Expression { expression: value, .. } => self.expression(value),
            Stmt::Assignment { target, value, span, .. }
            | Stmt::CompoundAssignment { target, value, span, .. } => {
                self.note(Found::Change, *span);
                target.indexes().into_iter().for_each(|index| self.expression(index));
                self.expression(value);
            }
            Stmt::Return { value, span, .. } => {
                self.note(Found::Exit, *span);
                value.iter().for_each(|value| self.expression(value));
            }
            Stmt::If { condition, then_branch, else_branch, span, .. } => {
                self.conditional(*span, condition);
                self.branches(then_branch, else_branch.as_ref());
            }
            Stmt::Loop(body) | Stmt::Block(body) => self.block(body),
            Stmt::ForRange { start, end, body, .. } => {
                self.expression(start);
                self.expression(end);
                self.block(body);
            }
            Stmt::ForArray { collection, body, .. } => {
                self.expression(collection);
                self.block(body);
            }
            Stmt::Break { span, .. } | Stmt::Continue { span, .. } => self.note(Found::Exit, *span),
            Stmt::Drop { span, .. } => self.note(Found::Change, *span),
        }
    }

    fn conditional(&mut self, span: SourceSpan, part: &Expr) {
        self.note(Found::Conditional, span);
        self.expression(part);
    }

    fn branches(&mut self, then_branch: &Block, else_branch: Option<&IfBranch>) {
        self.block(then_branch);
        match else_branch {
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(nested)) => self.expression(nested),
            None => {}
        }
    }

    fn case_branch(&mut self, branch: &CaseBranch) {
        branch.guard.iter().for_each(|guard| self.expression(guard));
        match &branch.body {
            CaseBody::Expression(value) => self.expression(value),
            CaseBody::Block(block) => self.block(block),
        }
    }

    fn expression(&mut self, expression: &Expr) {
        match expression {
            Expr::If { condition, then_branch, else_branch, span, .. } => {
                self.conditional(*span, condition);
                self.branches(then_branch, else_branch.as_ref());
            }
            Expr::Case { subject, branches, span, .. } => {
                self.conditional(*span, subject);
                branches.iter().for_each(|branch| self.case_branch(branch));
            }
            Expr::Binary { left, right, .. } => {
                self.expression(left);
                self.expression(right);
            }
            _ => {
                match expression {
                    Expr::Try { span, .. } => self.note(Found::Exit, *span),
                    Expr::Call { .. } | Expr::StructLit { .. } => {
                        self.note(Found::Call, expression_span(expression));
                    }
                    _ => {}
                }
                let parts = expression.evaluated_parts();
                parts.into_iter().for_each(|part| self.expression(part));
            }
        }
    }
}
