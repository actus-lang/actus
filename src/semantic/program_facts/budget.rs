//! What a body costs in each limit of `meta bounded` (ADR-0095), as a plan that keeps the scopes of
//! the body. The analysis of a unit makes the plan of the calls, the loops and the allocations. The
//! drop contract of a value can lie in another module, so what the releases cost is added when
//! every unit is known (REQ-EFF-0013).

use std::collections::BTreeMap;

use crate::ast::{BoundedContract, Effect};
use crate::lexer::SourceSpan;

/// What a part of a body costs in each limit; `None` where no limit holds it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Cost {
    pub(crate) iterations: Option<u64>,
    pub(crate) calls: Option<u64>,
    pub(crate) call_depth: Option<u64>,
    pub(crate) allocations: Option<u64>,
    pub(crate) allocation_bytes: Option<u64>,
    pub(crate) io_bytes: Option<u64>,
    pub(crate) stack_bytes: Option<u64>,
}

impl Cost {
    pub(crate) const NONE: Self = Self {
        iterations: Some(0),
        calls: Some(0),
        call_depth: Some(0),
        allocations: Some(0),
        allocation_bytes: Some(0),
        io_bytes: Some(0),
        stack_bytes: Some(0),
    };
    pub(super) const UNKNOWN: Self = Self {
        iterations: None,
        calls: None,
        call_depth: None,
        allocations: None,
        allocation_bytes: None,
        io_bytes: None,
        stack_bytes: None,
    };

    /// One call of a verb or a contract that declares `effects` and `bounded`: the call itself and
    /// what the declaration allows. Allocations and bytes of a file or a network count for a callee
    /// that declares the effect.
    /// REQ-EFF-0004, REQ-EFF-0011, REQ-EFF-0013
    pub(crate) fn of_callee(effects: &[Effect], bounded: Option<&BoundedContract>) -> Self {
        let limit = |limit: fn(&BoundedContract) -> Option<u32>| {
            bounded.and_then(|bounded| limit(bounded).map(u64::from))
        };
        let bytes = |bytes: fn(&BoundedContract) -> Option<u64>| bounded.and_then(bytes);
        let allocates = effects.contains(&Effect::Allocation);
        let transfers =
            effects.iter().any(|effect| matches!(effect, Effect::Filesystem | Effect::Network));
        let when = |counts: bool, cost: Option<u64>| if counts { cost } else { Some(0) };
        Self {
            iterations: limit(|bounded| bounded.max_iterations),
            calls: add_known(limit(|bounded| bounded.max_calls), Some(1)),
            call_depth: add_known(limit(|bounded| bounded.max_call_depth), Some(1)),
            allocations: when(allocates, limit(|bounded| bounded.max_allocations)),
            allocation_bytes: when(allocates, bytes(|bounded| bounded.max_allocation_bytes)),
            io_bytes: when(transfers, bytes(|bounded| bounded.max_io_bytes)),
            stack_bytes: bytes(|bounded| bounded.max_stack_bytes),
        }
    }

    /// This cost and then `next`.
    pub(crate) fn then(self, next: Self) -> Self {
        Self {
            iterations: add_known(self.iterations, next.iterations),
            calls: add_known(self.calls, next.calls),
            call_depth: max_known(self.call_depth, next.call_depth),
            allocations: add_known(self.allocations, next.allocations),
            allocation_bytes: add_known(self.allocation_bytes, next.allocation_bytes),
            io_bytes: add_known(self.io_bytes, next.io_bytes),
            stack_bytes: add_known(self.stack_bytes, next.stack_bytes),
        }
    }

    /// The larger cost of two ways of which one is taken.
    pub(super) fn or(self, other: Self) -> Self {
        Self {
            iterations: max_known(self.iterations, other.iterations),
            calls: max_known(self.calls, other.calls),
            call_depth: max_known(self.call_depth, other.call_depth),
            allocations: max_known(self.allocations, other.allocations),
            allocation_bytes: max_known(self.allocation_bytes, other.allocation_bytes),
            io_bytes: max_known(self.io_bytes, other.io_bytes),
            stack_bytes: max_known(self.stack_bytes, other.stack_bytes),
        }
    }

    /// This cost `count` times, or a number of times that only a run of the program tells: then what
    /// is cost once has no limit, and what is not cost is not cost by any number of times.
    /// REQ-EFF-0009
    pub(super) fn times(self, count: Option<u64>) -> Self {
        let times = |once: Option<u64>| match (once, count) {
            (Some(0), _) => Some(0),
            (Some(once), Some(count)) => Some(once.saturating_mul(count)),
            (None, _) | (_, None) => None,
        };
        Self {
            iterations: times(self.iterations),
            calls: times(self.calls),
            allocations: times(self.allocations),
            allocation_bytes: times(self.allocation_bytes),
            io_bytes: times(self.io_bytes),
            ..self
        }
    }

    /// The first limit of `contract` that the cost does not keep: its name, what it allows and what
    /// the cost needs, `None` for a cost without a limit.
    pub(crate) fn beyond(
        &self,
        contract: &BoundedContract,
    ) -> Option<(&'static str, u64, Option<u64>)> {
        let count = |limit: Option<u32>| limit.map(u64::from);
        let limits = [
            ("max_iterations", count(contract.max_iterations), self.iterations),
            ("max_calls", count(contract.max_calls), self.calls),
            ("max_call_depth", count(contract.max_call_depth), self.call_depth),
            ("max_allocations", count(contract.max_allocations), self.allocations),
            ("max_allocation_bytes", contract.max_allocation_bytes, self.allocation_bytes),
            ("max_stack_bytes", contract.max_stack_bytes, self.stack_bytes),
            ("max_io_bytes", contract.max_io_bytes, self.io_bytes),
        ];
        limits.into_iter().find_map(|(dimension, limit, required)| {
            let limit = limit?;
            required.is_none_or(|required| required > limit).then_some((dimension, limit, required))
        })
    }
}

/// How the parts of a body follow each other.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CostPlan {
    Known(Cost),
    /// Parts that are evaluated one after the other.
    Sequence(Vec<CostPlan>),
    /// Ways of which one is taken.
    Branches(Vec<CostPlan>),
    /// A loop, with the number of its turns where the program tells it.
    Repeated {
        turns: Option<u64>,
        turn: Box<CostPlan>,
    },
    /// A call with its arguments, which are one call deep themselves.
    Call {
        arguments: Box<CostPlan>,
        callee: Cost,
    },
    /// A scope of the body, which ends what it owns.
    Scope {
        span: SourceSpan,
        body: Box<CostPlan>,
    },
}

/// What ends in each scope of a body, by the span of the scope.
pub(super) type EndedInScopes = BTreeMap<SourceSpan, Cost>;

impl CostPlan {
    pub(crate) const NONE: Self = Self::Known(Cost::NONE);

    /// What the parts of the plan cost, without the releases.
    pub(crate) fn cost(&self) -> Cost {
        self.cost_with(&mut EndedInScopes::new())
    }

    /// What the plan costs with what `ended` says to end in its scopes, which is taken out of it.
    /// Of two scopes with one span, which a rewritten `?` has, the outer one takes it: it ends
    /// there on every way.
    /// REQ-EFF-0013
    pub(super) fn cost_with(&self, ended: &mut EndedInScopes) -> Cost {
        match self {
            Self::Known(cost) => *cost,
            Self::Sequence(parts) => {
                parts.iter().fold(Cost::NONE, |cost, part| cost.then(part.cost_with(ended)))
            }
            Self::Branches(ways) => {
                ways.iter().fold(Cost::NONE, |cost, way| cost.or(way.cost_with(ended)))
            }
            Self::Repeated { turns, turn } => {
                let cost = turn.cost_with(ended).times(*turns);
                Cost { iterations: add_known(cost.iterations, *turns), ..cost }
            }
            Self::Call { arguments, callee } => {
                let arguments = arguments.cost_with(ended);
                let deep = add_known(arguments.call_depth, Some(1));
                Cost { call_depth: deep, ..arguments }.then(*callee)
            }
            Self::Scope { span, body } => {
                let released = ended.remove(span).unwrap_or(Cost::NONE);
                body.cost_with(ended).then(released)
            }
        }
    }

    /// The innermost scope that `place` lies in.
    pub(super) fn scope_at(&self, place: SourceSpan) -> Option<SourceSpan> {
        let first = |parts: &[Self]| parts.iter().find_map(|part| part.scope_at(place));
        match self {
            Self::Known(_) => None,
            Self::Sequence(parts) | Self::Branches(parts) => first(parts),
            Self::Repeated { turn, .. } => turn.scope_at(place),
            Self::Call { arguments, .. } => arguments.scope_at(place),
            Self::Scope { span, body } => {
                let holds = span.start <= place.start && place.end <= span.end;
                body.scope_at(place).or_else(|| holds.then_some(*span))
            }
        }
    }
}

fn max_known(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    Some(left?.max(right?))
}

fn add_known(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    Some(left?.saturating_add(right?))
}
