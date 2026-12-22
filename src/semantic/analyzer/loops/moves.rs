use std::collections::BTreeSet;

use crate::ast::{Block, CaseBody, Expr, IfBranch, Place, Stmt};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{
    BranchConstruct, SemanticError, SemanticErrorKind, describe_ownership,
};
use crate::semantic::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};
use crate::semantic::ownership::LoopArenas;
use crate::semantic::state::OwnershipState;

impl Analyzer {
    /// Records the ownership of every binding declared before a loop, so the
    /// back edges of its body can be compared against it (ADR-0016), and
    /// the names that `body` assigns whole before any other use.
    pub(in crate::semantic::analyzer) fn enter_loop_ownership(&mut self, body: &Block) {
        let entry = self.model.bindings.iter().map(|binding| binding.ownership.clone()).collect();
        self.loop_entry_ownership.push(entry);
        self.loop_break_ownership.push(Vec::new());
        self.loop_names.push(LoopNames::of(body));
        self.loop_arenas.push(LoopArenas::at(&self.ended_arenas));
        self.enter_loop_views();
    }

    /// Records the ownership of the bindings declared before the innermost
    /// loop at one of its `break` statements. A `break` belongs to its
    /// innermost loop only, and the state at a `return` is never recorded.
    /// REQ-OWN-0015: a `break` belongs to its innermost loop and a `return` is never recorded.
    pub(in crate::semantic::analyzer) fn record_loop_break(&mut self) {
        self.break_loop_views();
        self.leave_turn_with_arenas();
        let Some(entry) = self.loop_entry_ownership.last() else { return };
        let state = self.model.bindings[..entry.len()]
            .iter()
            .map(|binding| binding.ownership.clone())
            .collect();
        if let Some(breaks) = self.loop_break_ownership.last_mut() {
            breaks.push(state);
        }
    }

    /// The state after a loop is the join of the states of every path that
    /// leaves it: each `break`, and for a `for` loop also its normal exit,
    /// which holds the state at the loop entry because the back edges are
    /// checked against it. A value moved or dropped before a `break` is moved
    /// or dropped after the loop, so it is neither used nor cleaned up again.
    /// Paths that leave a binding in different states are rejected as the
    /// branches of an `if` are. A loop without a `break` is only left by
    /// `return`, and nothing after it runs; a `for` loop is also left before
    /// its first turn, where every binding is as it was when the loop was
    /// entered.
    /// REQ-OWN-0014: joins the states of every path that leaves the loop. REQ-OWN-0016: paths that
    /// disagree are rejected.
    fn join_loop_exits(
        &mut self,
        entry: Vec<OwnershipState>,
        normal_exit: bool,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let mut breaks = self.loop_break_ownership.pop().unwrap_or_default();
        if normal_exit {
            breaks.insert(0, entry);
        }
        let Some(first) = breaks.first() else { return Ok(()) };
        for other in breaks.iter().skip(1) {
            for (index, (expected, found)) in first.iter().zip(other).enumerate() {
                if expected != found {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::BranchStateMismatch {
                            name: self.written_name(index),
                            construct: BranchConstruct::Loop,
                            expected: describe_ownership(expected).to_owned(),
                            found: describe_ownership(found).to_owned(),
                        },
                        span,
                    });
                }
            }
        }
        for (index, ownership) in first.iter().enumerate() {
            if self.model.bindings[index].ownership != *ownership {
                let joined = Transition::new(
                    OwnershipEventKind::Joined,
                    OwnershipCause::BranchJoin(BranchConstruct::Loop),
                    end_of(span),
                );
                self.record_ownership(index, ownership.clone(), joined);
            }
        }
        Ok(())
    }

    /// Checks the end of one loop-body iteration, unless the body always
    /// leaves through `break`, `continue` or `return` and never reaches it,
    /// then joins the states of the paths that leave the loop. `normal_exit`
    /// is true for a `for` loop, which can also end without a `break`.
    pub(in crate::semantic::analyzer) fn leave_loop_ownership(
        &mut self,
        body: &Block,
        normal_exit: bool,
        body_result: Result<(), SemanticError>,
    ) -> Result<(), SemanticError> {
        let result = body_result.and_then(|()| {
            if block_ends_iteration(body) {
                Ok(())
            } else {
                self.carry_loop_views();
                self.reject_moves_into_next_iteration()
            }
        });
        let kept = self.leave_loop_views(normal_exit);
        let entry = self.loop_entry_ownership.pop().unwrap_or_default();
        self.loop_names.pop();
        if let Some(arenas) = self.loop_arenas.pop() {
            arenas.join(&mut self.ended_arenas);
        }
        result?;
        let kept = kept?;
        self.reject_changes_of_carried_views(body, &kept)?;
        self.keep_loop_views(kept, body.span);
        self.join_loop_exits(entry, normal_exit, body.span)
    }

    /// A binding declared before the loop and live when the loop was entered
    /// must still be in that state wherever the body starts the next
    /// iteration: at a `continue` and at the end of the body. The body is
    /// analysed once, so a move that survives to such a point would otherwise
    /// be repeated by the next iteration and free the value twice. Values
    /// declared inside the body are new in every iteration and are not
    /// compared; a path that leaves the loop never reaches this check.
    /// REQ-OWN-0015: a `continue` goes to the back edge, so the state there is compared with the
    /// state at the loop entry. REQ-OWN-0050: a binding that the body assigns whole before any
    /// use is not used while moved; it is reported as the join of the loop entry and the back
    /// edge (E1061), not as a use (BUG-0246). REQ-OWN-0104: so is a binding
    /// that held no value, or not a whole one, and is given one that the turn
    /// keeps.
    pub(in crate::semantic::analyzer) fn reject_moves_into_next_iteration(
        &self,
    ) -> Result<(), SemanticError> {
        self.reject_values_of_ended_arenas()?;
        let Some(entry) = self.loop_entry_ownership.last() else { return Ok(()) };
        for (index, before) in entry.iter().enumerate() {
            let now = &self.model.bindings[index].ownership;
            let Some(&span) = self.ownership_change_spans.get(&index) else { continue };
            if before.is_live() && now != before && !now.is_given_back_after(before) {
                return Err(SemanticError { kind: self.moved_by_a_turn(index, before), span });
            }
            if now.is_given_back_after(before) {
                return Err(SemanticError { kind: self.turn_mismatch(index, before), span });
            }
        }
        Ok(())
    }

    /// A turn moves the binding `index`, which was in the state `before` where
    /// the loop was entered: a use, unless every turn gives it a value first.
    fn moved_by_a_turn(&self, index: usize, before: &OwnershipState) -> SemanticErrorKind {
        let name = &self.model.bindings[index].name;
        match self.loop_names.last().is_some_and(|names| names.assigned_first(name)) {
            true => self.turn_mismatch(index, before),
            false => self.moved_in_previous_iteration(index),
        }
    }

    /// The binding `index` is in two states where a turn begins: `before` in
    /// the first one, and as the turn before leaves it in every other.
    fn turn_mismatch(&self, index: usize, before: &OwnershipState) -> SemanticErrorKind {
        let binding = &self.model.bindings[index];
        SemanticErrorKind::BranchStateMismatch {
            name: self.written_name(index),
            construct: BranchConstruct::LoopIteration,
            expected: describe_ownership(before).to_owned(),
            found: describe_ownership(&binding.ownership).to_owned(),
        }
    }
}

/// The names that the body of a loop uses.
pub(crate) struct LoopNames {
    named: BTreeSet<String>,
    assigned_first: BTreeSet<String>,
    pub(crate) span: SourceSpan,
}

impl LoopNames {
    /// The names that `body` uses, and of them the ones that it assigns whole,
    /// with a value that does not name them, before any other statement names
    /// them. A move of such a binding is never used by the next iteration,
    /// which gives it a new value first; the loop is still rejected, because
    /// the binding is live when the loop is entered and moved at the end of an
    /// iteration (REQ-OWN-0050), but the diagnostic names that join instead of
    /// a use (BUG-0246). Only the top-level statements are read: an assignment
    /// inside a branch may not run, so a name first written there is not in
    /// the set.
    fn of(body: &Block) -> Self {
        let mut named = BTreeSet::new();
        let mut assigned_first = BTreeSet::new();
        for statement in &body.statements {
            if let Stmt::Assignment { target: Place::Binding { name, .. }, value, .. } = statement
                && !named.contains(name)
            {
                let mut value_names = BTreeSet::new();
                crate::semantic::written_names::expression_names(value, &mut value_names);
                if !value_names.contains(name) {
                    assigned_first.insert(name.clone());
                }
            }
            crate::semantic::written_names::statement_names(statement, &mut named);
        }
        Self { named, assigned_first, span: body.span }
    }

    fn assigned_first(&self, name: &str) -> bool {
        self.assigned_first.contains(name)
    }

    /// Whether a turn can read what an earlier one, or the code before the
    /// loop, left in `name`.
    pub(crate) fn reads_from_before(&self, name: &str) -> bool {
        self.named.contains(name) && !self.assigned_first.contains(name)
    }
}

/// Whether every path through `block` ends the turn: a statement of it does, and what follows
/// that statement is never reached.
/// REQ-OWN-0104
fn block_ends_iteration(block: &Block) -> bool {
    block.statements.iter().any(|statement| {
        match statement {
        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => true,
        Stmt::Block(inner) => block_ends_iteration(inner),
        Stmt::If { then_branch, else_branch, .. } => {
            if_ends_iteration(then_branch, else_branch.as_ref())
        }
        Stmt::Expression { expression: Expr::Case { branches, .. }, .. } => {
            !branches.is_empty()
                && branches.iter().all(|branch| {
                    matches!(&branch.body, CaseBody::Block(block) if block_ends_iteration(block))
                })
        }
        _ => false,
    }
    })
}

fn if_ends_iteration(then_branch: &Block, else_branch: Option<&IfBranch>) -> bool {
    block_ends_iteration(then_branch)
        && match else_branch {
            Some(IfBranch::Block(block)) => block_ends_iteration(block),
            Some(IfBranch::ElseIf(expression)) => match expression.as_ref() {
                Expr::If { then_branch, else_branch, .. } => {
                    if_ends_iteration(then_branch, else_branch.as_ref())
                }
                _ => false,
            },
            None => false,
        }
}
