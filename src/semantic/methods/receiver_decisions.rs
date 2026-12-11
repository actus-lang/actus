//! What the calls `name(self: ROLE x, ...)` of a unit mean, wherever its bodies are analysed.

use std::collections::{BTreeMap, BTreeSet};

use crate::lexer::SourceSpan;

use super::super::model::SemanticModel;

/// What a call `name(self: ROLE x, ...)` names.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
enum ReceiverDecision {
    /// The verb `name`.
    Verb,
    /// The method `name` of this role.
    Method(String),
}

/// What each call `name(self: ROLE x, ...)` of a unit names: the unit that writes a call decides
/// it, by what it knows. An instance of one of its generic verbs is analysed again beside types
/// and performances that the unit does not know, and for a type that can perform several roles
/// with a method of that name; the call keeps its meaning.
///
/// REQ-MOD-0028
#[derive(Clone, Debug, Default)]
pub(crate) struct ReceiverDecisions {
    /// By the span and the name of the call. A call without an entry was not resolved yet.
    calls: BTreeMap<(usize, usize, String), BTreeSet<ReceiverDecision>>,
}

impl ReceiverDecisions {
    /// The decisions of the unit whose analysis gave `model`.
    pub(crate) fn of(model: &SemanticModel) -> Self {
        let methods = model
            .receiver_calls
            .iter()
            .map(|fact| (fact.span, &fact.callee, ReceiverDecision::Method(fact.role.clone())));
        let verbs = model
            .verb_receiver_calls
            .iter()
            .map(|call| (call.span, &call.callee, ReceiverDecision::Verb));
        let mut decisions = Self::default();
        for (span, callee, decision) in methods.chain(verbs) {
            let key = (span.start, span.end, callee.clone());
            decisions.calls.entry(key).or_default().insert(decision);
        }
        decisions
    }

    /// Whether the call of `callee` at `span` can name the verb `callee`.
    pub(in crate::semantic) fn allows_verb(&self, callee: &str, span: SourceSpan) -> bool {
        self.allows(callee, span, &ReceiverDecision::Verb)
    }

    /// Whether the call of `callee` at `span` can name the method of `role`.
    pub(in crate::semantic) fn allows_role(
        &self,
        callee: &str,
        span: SourceSpan,
        role: &str,
    ) -> bool {
        self.allows(callee, span, &ReceiverDecision::Method(role.to_owned()))
    }

    fn allows(&self, callee: &str, span: SourceSpan, decision: &ReceiverDecision) -> bool {
        let decided = self.calls.get(&(span.start, span.end, callee.to_owned()));
        decided.is_none_or(|decided| decided.contains(decision))
    }
}
