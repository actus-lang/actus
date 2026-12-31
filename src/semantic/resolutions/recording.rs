//! Where the analysis makes the records of what the calls and the variants of a program name.

use crate::ast::{Argument, HeldType, NodeId, TypeId};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::VerbSignature;

use super::callable::CallableId;
use super::model::{Callee, LanguageAction, Resolution, ResolvedCall, ResolvedVariant};

impl Callee {
    /// REQ-CG-0089, REQ-CG-0091: the verb that `signature` belongs to, with the type arguments
    /// `given` to it by the call or by the instance that it is, or the action of the language that
    /// it declares. `None` when no declaration was found for the verb or for a type argument.
    pub(in crate::semantic) fn of_verb(
        signature: &VerbSignature,
        given: Vec<Option<HeldType>>,
    ) -> Option<Self> {
        let type_arguments = given.into_iter().collect::<Option<Vec<_>>>()?;
        if signature.intrinsic == Some(crate::ast::IntrinsicVerb::Box) {
            return Some(Self::Language(LanguageAction::Box(*type_arguments.first()?)));
        }
        Some(Self::Callable(CallableId::Verb { verb: signature.identity?, type_arguments }))
    }

    /// Whether `other` has the declaration of this callee; two calls of one generic verb have, with
    /// whatever type arguments.
    /// REQ-CG-0095
    pub(in crate::semantic) fn has_declaration_of(&self, other: &Self) -> bool {
        let verb = |callee: &Self| match callee {
            Self::Callable(CallableId::Verb { verb, .. }) => Some(*verb),
            _ => None,
        };
        self == other || verb(self).is_some_and(|own| verb(other) == Some(own))
    }
}

impl Analyzer {
    /// REQ-CG-0090: records that the call `call` names `callee` and that its arguments stand for
    /// the parameters at the places `parameters`. It is made before the arguments are judged.
    pub(in crate::semantic) fn record_callee(
        &mut self,
        call: NodeId,
        callee: Callee,
        parameters: Vec<usize>,
    ) {
        self.assert_callee_agrees(call, &callee);
        let resolved = Resolution::Call(ResolvedCall { callee, parameters });
        self.nodes.resolutions.record(call, resolved);
    }

    /// REQ-CG-0090: records that the call `call` names `action`, whose parameters have the names
    /// `parameters`. The arguments are bound to them: each stands for the one that its label names,
    /// or without a label for the one at its place.
    pub(in crate::semantic) fn record_action(
        &mut self,
        call: NodeId,
        action: LanguageAction,
        parameters: &[&str],
        arguments: &[Argument],
    ) {
        let place = |(position, argument): (usize, &Argument)| {
            let label = argument.name.as_deref();
            label
                .and_then(|label| parameters.iter().position(|name| *name == label))
                .unwrap_or(position)
        };
        let places = arguments.iter().enumerate().map(place).collect();
        self.record_callee(call, Callee::Language(action), places);
    }

    /// REQ-CG-0092: records that the constructor or the pattern `node` names the variant at the
    /// place `variant` of the enum type `enum_type`, and that its arguments or sub-patterns stand
    /// for the payload slots at the places `slots`.
    pub(in crate::semantic) fn record_variant(
        &mut self,
        node: NodeId,
        enum_type: Option<TypeId>,
        variant: usize,
        slots: Vec<usize>,
    ) {
        let Some(enum_type) = enum_type else { return };
        let resolved = Resolution::Variant(ResolvedVariant { enum_type, variant, slots });
        self.nodes.resolutions.record(node, resolved);
    }
}

/// What a call names, as the visit of the call takes it.
pub(in crate::semantic) struct NamedCallee {
    /// The callee; `None` when no declaration was found for a part of it.
    pub(in crate::semantic) callee: Option<Callee>,
    /// Its signature, with the types spelled as the unit spells them.
    pub(in crate::semantic) signature: VerbSignature,
    /// Whether the receiver, the first argument, is judged already: its judgement found the method.
    pub(in crate::semantic) receiver_judged: bool,
}
