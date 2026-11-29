use crate::lexer::SourceSpan;

use super::super::analyzer::{
    Analyzer, canonical_type_name, type_contains_float, type_name_text_contains_float,
};
use super::super::errors::{RealtimeError, SemanticError, SemanticErrorKind};
use super::VerbSignature;

impl Analyzer {
    pub(super) fn validate_effects(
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
        self.validate_capabilities(callee, signature, span)?;
        self.validate_bounded_call(callee, signature, span)?;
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
        if self.current_realtime && self.current_verb_name.as_deref() == Some(callee) {
            return Err(SemanticError {
                kind: SemanticErrorKind::Realtime(RealtimeError::UnboundedRecursion),
                span,
            });
        }
        Ok(())
    }

    fn validate_bounded_call(
        &self,
        callee: &str,
        signature: &VerbSignature,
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
        if self.current_bounded.is_some() && self.current_verb_name.as_deref() == Some(callee) {
            return Err(bounded_error("max_call_depth", 0, "recursive call path", span));
        }
        Ok(())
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
