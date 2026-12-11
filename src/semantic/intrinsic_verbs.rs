//! The verbs that the language performs, as the standard library declares them
//! with `meta intrinsic("<name>")` (ADR-0134).
//!
//! The declaration tells a caller what the action does to each participant. A
//! call of the verb is checked like the call of any verb, and code generation
//! performs the action.

use crate::ast::{DeclarationIdentity, ExternalVerbDecl};

use super::analyzer::Analyzer;
use super::errors::{IntrinsicDeclarationError, SemanticError, SemanticErrorKind};

/// The package whose declarations the compiler owns; no other package takes the name.
const STANDARD_LIBRARY: &str = "std";

impl Analyzer {
    /// Checks the declaration of an intrinsic verb in the module that declares it.
    /// REQ-TYPE-0045: the module is one of the standard library (`E1167`).
    pub(in crate::semantic) fn validate_intrinsic_declaration(
        &self,
        verb: &ExternalVerbDecl,
    ) -> Result<(), SemanticError> {
        if verb.intrinsic().is_none() || verb.module_import || is_declared_by_standard_library(verb)
        {
            return Ok(());
        }
        let error = IntrinsicDeclarationError::OutsideStandardLibrary { verb: verb.name.clone() };
        Err(SemanticError { kind: SemanticErrorKind::Intrinsic(error), span: verb.span })
    }
}

/// Whether the standard library declares `verb`.
fn is_declared_by_standard_library(verb: &ExternalVerbDecl) -> bool {
    let identity = verb.identity.map(crate::ast::DeclarationId::identity);
    identity.and_then(DeclarationIdentity::declared_package) == Some(STANDARD_LIBRARY)
}
