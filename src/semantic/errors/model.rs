use super::kinds::SemanticErrorKind;
use crate::lexer::SourceSpan;
use crate::semantic::calls::VerbSignature;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SemanticError {
    pub kind: SemanticErrorKind,
    pub span: SourceSpan,
}

impl SemanticErrorKind {
    /// The label `name` in a call of `callee`, which declares no such parameter.
    pub(in crate::semantic) fn unknown_parameter(callee: &str, name: &str) -> Self {
        Self::UnknownParameter {
            callee: callee.to_owned(),
            name: name.to_owned(),
            parameters: Vec::new(),
        }
    }

    /// An argument for `parameter` of `callee` that does not take part in the role that it needs.
    pub(in crate::semantic) fn invalid_argument_role(callee: &str, parameter: &str) -> Self {
        Self::InvalidArgumentRole {
            callee: callee.to_owned(),
            parameter: parameter.to_owned(),
            declared: None,
        }
    }
}

impl SemanticError {
    /// The error of a participant of a call that was resolved to what `signature` declares: it says
    /// what the parameters of the callee are, so that nobody searches the callee again by its name.
    /// An action of the language declares none, and a form that is no call has no callee.
    /// REQ-CG-0095
    pub(in crate::semantic) fn declared_by(mut self, signature: &VerbSignature) -> Self {
        match &mut self.kind {
            SemanticErrorKind::InvalidArgumentRole { parameter, declared, .. } => {
                let mut parameters = signature.params.iter();
                *declared = parameters
                    .find(|(name, ..)| name == parameter)
                    .map(|(_, role, _)| role.clone());
            }
            SemanticErrorKind::UnknownParameter { parameters, .. } => {
                *parameters = signature.params.iter().map(|(name, ..)| name.clone()).collect();
            }
            _ => {}
        }
        self
    }
}
