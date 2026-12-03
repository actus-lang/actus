//! A binding that holds a `Result` or an `Option` and that nothing in its scope uses
//! (REQ-TYPE-0023). It is the discard of REQ-TYPE-0018 seen from the binding that holds the
//! value: the value was produced and nobody took part in its outcome.

use crate::ast::{Expr, Role};
use crate::lexer::SourceSpan;
use crate::semantic::{UnhandledCarrier, UnhandledValue, UnusedBinding};

use super::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

/// The declaration `erg name = initializer;` of a binding that holds a `Result` or an
/// `Option`, kept until the end of its verb, when it is known whether anything used it.
pub(crate) struct UnhandledCandidate {
    index: usize,
    value: UnhandledValue,
    declaration: SourceSpan,
}

impl Analyzer {
    /// REQ-TYPE-0023: remembers an `erg` declaration whose binding holds a `Result` or an
    /// `Option`. The marks that the declaration itself made are cleared first, so that only a
    /// later mention of the name counts as a use.
    pub(super) fn register_unhandled_candidate(
        &mut self,
        role: &Role,
        name: &str,
        index: usize,
        initializer: &Expr,
        declaration: SourceSpan,
    ) {
        self.used_bindings.get_mut().remove(&index);
        if *role != Role::Erg || name.starts_with("__actus_generated_") {
            return;
        }
        let declared = self.binding_type_names.get(&index).map(|type_name| {
            let normalized = self.normalize_imported_type_name(type_name);
            match normalized.name.as_str() {
                "Result" => Some(UnhandledCarrier::Result),
                "Option" => Some(UnhandledCarrier::Option),
                _ => None,
            }
        });
        let Some(carrier) = declared.flatten().or_else(|| self.unhandled_carrier(initializer))
        else {
            return;
        };
        let callee = match initializer {
            Expr::Call { callee, .. } => Some(callee.clone()),
            _ => None,
        };
        let value = UnhandledValue {
            carrier,
            callee,
            try_compatible: self.try_is_compatible(initializer),
            unused_binding: Some(UnusedBinding {
                name: name.to_owned(),
                initializer: super::super::validation::expression_span(initializer),
                // A unit variant (`Option[Int].None`) has no call form for `drop` to read.
                initializer_is_fresh: matches!(initializer, Expr::Call { .. })
                    || matches!(initializer, Expr::Constructor { arguments, .. } if !arguments.is_empty()),
            }),
        };
        self.unhandled_candidates.push(UnhandledCandidate { index, value, declaration });
    }

    /// REQ-TYPE-0023: at the end of a verb, the first declaration whose binding holds a `Result`
    /// or an `Option` and was never mentioned is rejected with `E1120`. The name counts as used
    /// anywhere in the scope, in any role and on any path; the check is not path sensitive.
    pub(in crate::semantic) fn reject_unused_unhandled(&self) -> Result<(), SemanticError> {
        let used = self.used_bindings.borrow();
        let unused = self
            .unhandled_candidates
            .iter()
            .filter(|candidate| !used.contains(&candidate.index))
            .min_by_key(|candidate| candidate.declaration.start);
        match unused {
            Some(candidate) => Err(SemanticError {
                kind: SemanticErrorKind::UnhandledValueIgnored(candidate.value.clone()),
                span: candidate.declaration,
            }),
            None => Ok(()),
        }
    }
}
