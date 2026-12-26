//! What the value of an `if` or a `case` observes and holds (ADR-0046 2.3,
//! ADR-0146): the union over its arms. An arm is asked while its own bindings
//! are live, since nothing names them once the arm ends.

use std::collections::BTreeSet;

use crate::ast::{Block, CaseBody, Expr, Role, Stmt};
use crate::lexer::SourceSpan;

use super::observed::Origin;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::shapes::expression_span;
use crate::semantic::errors::SemanticError;
use crate::semantic::ownership::LocalArena;

/// What the value of an `if` or a `case` observes and holds, the union over its arms, each read
/// while its own bindings are live.
#[derive(Clone, Debug, Default)]
pub(crate) struct ConditionalOrigin {
    pub(in crate::semantic) viewed: Origin,
    pub(in crate::semantic) held: Origin,
    /// What a part that is a view observes once it is given the value.
    pub(in crate::semantic) as_view: Origin,
    /// The arenas that the value lies in or holds.
    pub(in crate::semantic) arenas: BTreeSet<usize>,
    /// An arena made by the verb that an arm yields, alone or in a value.
    pub(in crate::semantic) local_arena: Option<LocalArena>,
}

impl ConditionalOrigin {
    pub(in crate::semantic) fn with(mut self, other: Self) -> Self {
        self.arenas.extend(other.arenas);
        Self {
            viewed: self.viewed.with(other.viewed),
            held: self.held.with(other.held),
            as_view: self.as_view.with(other.as_view),
            arenas: self.arenas,
            local_arena: self.local_arena.or(other.local_arena),
        }
    }
}

impl Analyzer {
    /// What the value of an arm observes and holds. It is asked while the bindings of the arm are
    /// live, and so is what else is known of the value.
    /// An owner that the value names leaves the arm as the value, so nothing holds it.
    /// REQ-VIEW-0094, REQ-VIEW-0025
    fn arm_origin(&mut self, value: &Expr) -> Result<ConditionalOrigin, SemanticError> {
        self.judge_arm(value);
        if self.is_scalar_value(value) {
            return Ok(ConditionalOrigin::default());
        }
        let names_owner = value
            .place_root()
            .and_then(|root| self.named_binding(root, expression_span(value)))
            .is_some_and(|index| self.model.bindings[index].role != Role::Abs);
        let viewed = if names_owner { self.unheld() } else { self.viewed_by(value) };
        let held = self.views_in(value);
        let as_view = match names_owner && !self.is_observed(value) {
            true => viewed.clone().with(held.clone()),
            false => self.views_as_view(value),
        };
        let origin = ConditionalOrigin {
            viewed,
            held,
            as_view,
            arenas: self.arena_provenances(value),
            local_arena: self.local_arena_in(value),
        };
        self.reject_views_of_arm_owners(value, &origin)?;
        Ok(origin)
    }

    /// Rejects the value of an arm that holds a view of a participant that the arm declares,
    /// which ends with the arm.
    /// REQ-VIEW-0113
    fn reject_views_of_arm_owners(
        &self,
        value: &Expr,
        origin: &ConditionalOrigin,
    ) -> Result<(), SemanticError> {
        let span = expression_span(value);
        if !self.value_tail_spans.contains(&(span.start, span.end)) {
            return Ok(());
        }
        let depth = self.scopes.len();
        let owners = origin.viewed.bindings().into_iter().chain(origin.held.bindings());
        match owners.into_iter().find(|owner| self.binding_scope_depth[owner] >= depth) {
            Some(owner) => Err(self.escaping_field_view(value, Some(owner), span)),
            None => Ok(()),
        }
    }

    /// [`Analyzer::arm_origin`] of the value of `block`: its last expression, or the `if` in its
    /// place.
    pub(in crate::semantic) fn block_origin(
        &mut self,
        block: &Block,
    ) -> Result<ConditionalOrigin, SemanticError> {
        match block.statements.last() {
            Some(Stmt::Expression { expression, .. }) => self.arm_origin(expression),
            Some(Stmt::If { span, else_branch: Some(_), .. }) => Ok(self.conditional_origin(*span)),
            _ => Ok(ConditionalOrigin::default()),
        }
    }

    pub(in crate::semantic) fn case_body_origin(
        &mut self,
        body: &CaseBody,
    ) -> Result<ConditionalOrigin, SemanticError> {
        match body {
            CaseBody::Expression(value) => self.arm_origin(value),
            CaseBody::Block(block) => self.block_origin(block),
        }
    }

    /// Keeps what the `if` or `case` at `span` observes and holds, the union over its arms.
    pub(in crate::semantic) fn record_conditional_origin(
        &mut self,
        span: SourceSpan,
        origin: ConditionalOrigin,
    ) {
        self.conditional_origins.insert(self.expression_cache_key(span), origin);
    }

    /// The value of the `if` or `case` at `span` brings `arena` along.
    pub(in crate::semantic) fn give_conditional_arena(&mut self, span: SourceSpan, arena: usize) {
        if let Some(origin) = self.conditional_origins.get_mut(&self.expression_cache_key(span)) {
            origin.arenas = BTreeSet::from([arena]);
        }
    }

    /// What the `if` or `case` at `span`, which was analysed, observes and holds.
    pub(in crate::semantic) fn conditional_origin(&self, span: SourceSpan) -> ConditionalOrigin {
        self.conditional_origins.get(&self.expression_cache_key(span)).cloned().unwrap_or_else(
            || panic!("internal compiler error: the conditional at {span:?} is not analysed"),
        )
    }
}
