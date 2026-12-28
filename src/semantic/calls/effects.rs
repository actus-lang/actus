use crate::lexer::SourceSpan;

use super::super::analyzer::{Analyzer, type_contains_float};
use super::super::errors::{RealtimeError, SemanticError, SemanticErrorKind};
use super::VerbSignature;
use crate::semantic::resolutions::{CallableId, Callee};

impl Analyzer {
    /// REQ-EFF-0004: the effect, capability, determinism, realtime and bounded
    /// contracts of the verb being analysed on one call; `named` is what the
    /// call names.
    pub(super) fn validate_effects(
        &self,
        callee: &str,
        signature: &VerbSignature,
        named: Option<&Callee>,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.validate_declared_effects(callee, signature, span)?;
        self.validate_capabilities(callee, signature, span)?;
        self.validate_bounded_call(callee, signature, named, span)?;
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
        if self.current_realtime && self.calls_current_body(named) {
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
        named: Option<&Callee>,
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
        if self.current_bounded.is_some() && self.calls_current_body(named) {
            return Err(bounded_error("max_call_depth", 0, "recursive call path", span));
        }
        Ok(())
    }

    /// REQ-EFF-0004, REQ-CG-0095, BUG-0203: whether a call of `named` takes the
    /// body being analysed itself, by the declaration it resolved to and not by
    /// its name. A verb calls itself through a call of the verb, also when it is
    /// generic and the call gives other types. A performed method calls itself
    /// through the method that the same type performs, or through that method of
    /// the role on a generic or `dynamic` receiver, which may dispatch to it.
    fn calls_current_body(&self, named: Option<&Callee>) -> bool {
        let (Some(current), Some(named)) = (&self.current_callable, named) else { return false };
        match (current, named) {
            (
                CallableId::Verb { verb: current, .. },
                Callee::Callable(CallableId::Verb { verb, .. }),
            ) => current == verb,
            (current @ CallableId::Performed { .. }, Callee::Callable(called)) => current == called,
            (
                CallableId::Performed { method: current, .. },
                Callee::Bound { method, .. } | Callee::Dynamic { method },
            ) => current == method,
            (CallableId::Verb { .. }, _) | (_, Callee::Language(_)) => false,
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
    signature.params.iter().any(|(_, _, type_name)| type_contains_float(type_name))
        || signature.return_type_name.as_ref().is_some_and(type_contains_float)
}
