use crate::lexer::SourceSpan;

use super::super::analyzer::{
    Analyzer, canonical_type_name, type_contains_float, type_name_text_contains_float,
};
use super::super::errors::{RealtimeError, SemanticError, SemanticErrorKind};
use super::super::model::ReceiverCallTarget;
use super::VerbSignature;

impl Analyzer {
    /// REQ-EFF-0004: the effect, capability, determinism, realtime and bounded
    /// contracts of the verb being analysed on one call; `role_method` is the
    /// role method the call resolved to, `None` for a call of a verb.
    pub(super) fn validate_effects(
        &self,
        callee: &str,
        signature: &VerbSignature,
        role_method: Option<&ReceiverCallTarget>,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_declared_effects(callee, signature, span)?;
        self.validate_capabilities(callee, signature, span)?;
        self.validate_bounded_call(callee, signature, role_method, span)?;
        if self.current_deterministic && signature_contains_float(signature) {
            return Err(SemanticError {
                kind: SemanticErrorKind::DeterministicFloatingPoint,
                span,
            });
        }
        if self.current_realtime && signature_contains_float(signature) {
            return Err(SemanticError {
                kind: SemanticErrorKind::Realtime(RealtimeError::FloatingPoint),
                span,
            });
        }
        if self.current_realtime && self.calls_current_verb(callee, role_method) {
            return Err(SemanticError {
                kind: SemanticErrorKind::Realtime(RealtimeError::UnboundedRecursion),
                span,
            });
        }
        Ok(())
    }

    /// The effects of the callee: none in a realtime verb, no nondeterministic
    /// one in a deterministic verb, and each one declared by the caller.
    fn validate_declared_effects(
        &self,
        callee: &str,
        signature: &VerbSignature,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        for effect in &signature.effects {
            if self.current_realtime {
                return Err(SemanticError {
                    kind: SemanticErrorKind::Realtime(RealtimeError::Effect {
                        callee: callee.to_owned(),
                        effect: *effect,
                    }),
                    span,
                });
            }
            if self.current_deterministic && effect.is_nondeterministic() {
                return Err(SemanticError {
                    kind: SemanticErrorKind::NondeterministicCall {
                        callee: callee.to_owned(),
                        effect: *effect,
                    },
                    span,
                });
            }
            if !self.current_effects.contains(effect) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::UndeclaredEffect {
                        callee: callee.to_owned(),
                        effect: *effect,
                    },
                    span,
                });
            }
        }
        Ok(())
    }

    /// REQ-EFF-0004: a bounded verb calls only bounded callees and never
    /// itself.
    fn validate_bounded_call(
        &self,
        callee: &str,
        signature: &VerbSignature,
        role_method: Option<&ReceiverCallTarget>,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.current_bounded.is_some() && signature.bounded.is_none() {
            return Err(bounded_error(
                "max_calls",
                0,
                &format!("callee `{callee}` declares no bounded contract"),
                span,
            ));
        }
        if self.current_bounded.is_some() && self.calls_current_verb(callee, role_method) {
            return Err(bounded_error("max_call_depth", 0, "recursive call path", span));
        }
        Ok(())
    }

    /// REQ-EFF-0004, BUG-0203: whether a call takes the verb being analysed
    /// itself, by the declaration it resolved to and not by its name. A plain
    /// verb calls itself only through a call of the verb, never through a role
    /// method of its name. A performed method calls itself through the method
    /// that the same `perform` target performs, or through the role method of
    /// a generic or `dynamic` receiver, which may dispatch to it; a call of a
    /// verb of its name or of the method of another type takes another
    /// declaration.
    fn calls_current_verb(&self, callee: &str, role_method: Option<&ReceiverCallTarget>) -> bool {
        if self.current_verb_name.as_deref() != Some(callee) {
            return false;
        }
        match (self.current_performance_target.as_deref(), role_method) {
            (None, role_method) => role_method.is_none(),
            (Some(_), None) => false,
            (Some(target), Some(ReceiverCallTarget::Performed(type_name))) => {
                canonical_type_name(type_name) == target
            }
            (Some(_), Some(ReceiverCallTarget::Bound(_) | ReceiverCallTarget::Dynamic)) => true,
        }
    }

    fn validate_capabilities(
        &self,
        callee: &str,
        signature: &VerbSignature,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        for capability in &signature.capabilities {
            if !self.current_capabilities.contains(capability) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::UndeclaredCapability {
                        callee: callee.to_owned(),
                        capability: *capability,
                    },
                    span,
                });
            }
        }
        Ok(())
    }
}

fn bounded_error(dimension: &str, limit: u64, required: &str, span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::BoundedBudgetExceeded {
            dimension: dimension.to_owned(),
            limit,
            required: required.to_owned(),
        },
        span,
    }
}

fn signature_contains_float(signature: &VerbSignature) -> bool {
    signature
        .params
        .iter()
        .any(|(_, _, type_name)| type_name_text_contains_float(&canonical_type_name(type_name)))
        || signature.return_type_name.as_ref().is_some_and(type_contains_float)
}
