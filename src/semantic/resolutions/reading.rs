//! What the analysis reads back from the records of what the calls and the variants name.

use std::borrow::Cow;

use crate::ast::{Argument, Expr, NodeId, Role, TypeName};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::VerbSignature;

use super::model::{Callee, LanguageAction, Resolution, ResolvedCall};

impl Analyzer {
    /// What the call `call` names, once the analysis has resolved it.
    /// REQ-CG-0095
    pub(in crate::semantic) fn resolved_call(&self, call: NodeId) -> Option<&ResolvedCall> {
        match self.nodes.resolutions.of_node(call) {
            Some(Resolution::Call(resolved)) => Some(resolved),
            _ => None,
        }
    }

    /// Whether the call `call` was resolved to the action `action` of the language.
    /// REQ-CG-0095
    pub(in crate::semantic) fn names_action(&self, call: NodeId, action: LanguageAction) -> bool {
        self.resolved_call(call).is_some_and(|call| call.callee == Callee::Language(action))
    }

    /// The signature of what the call `call` names, with the types spelled as the unit spells them;
    /// `None` for a call that was not resolved and for an action of the language that takes the
    /// types of its operands.
    /// REQ-CG-0091, REQ-CG-0095
    pub(in crate::semantic) fn call_signature(
        &self,
        call: NodeId,
    ) -> Option<Cow<'_, VerbSignature>> {
        let mut signature = self.callees.signature_of(&self.resolved_call(call)?.callee)?;
        if let Cow::Owned(signature) = &mut signature {
            let parameters = signature.params.iter_mut().map(|(_, _, ty)| ty);
            for ty in parameters.chain(&mut signature.return_type_name) {
                self.declared_types.spell(ty);
            }
        }
        Some(signature)
    }

    /// The payload slot that each argument of the constructor `node`, or each sub-pattern of the
    /// pattern `node`, stands for, by its place in the declaration of the variant; `None` when
    /// the analysis has not resolved it.
    /// REQ-CG-0092, REQ-CG-0095
    pub(in crate::semantic) fn resolved_slots(&self, node: NodeId) -> Option<&[usize]> {
        match self.nodes.resolutions.of_node(node) {
            Some(Resolution::Variant(resolved)) => Some(&resolved.slots),
            _ => None,
        }
    }
}

impl ResolvedCall {
    /// The argument that stands for the parameter at the place `parameter`.
    /// REQ-CG-0090
    pub(in crate::semantic) fn argument_of<'a>(
        &self,
        parameter: usize,
        arguments: &'a [Argument],
    ) -> Option<&'a Argument> {
        self.parameters.iter().position(|place| *place == parameter).map(|at| &arguments[at])
    }

    /// The role, the type and the value of each of `arguments`, as `signature`, the signature of the
    /// callee, declares it.
    /// REQ-CG-0090
    pub(in crate::semantic) fn participants<'a>(
        &'a self,
        signature: &'a VerbSignature,
        arguments: &'a [Argument],
    ) -> impl Iterator<Item = (&'a Role, &'a TypeName, &'a Expr)> {
        arguments.iter().zip(&self.parameters).map(|(argument, parameter)| {
            let (_, role, ty) = &signature.params[*parameter];
            (role, ty, &argument.expression)
        })
    }
}
