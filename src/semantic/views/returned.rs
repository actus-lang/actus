//! The view that a verb declared `-> abs` returns (ADR-0021): a view of its one
//! `abs` parameter.

use crate::ast::{Expr, ReturnAccess, Role, TypeName};
use crate::lexer::SourceSpan;

use super::observed::{Origin, OriginRoot};
use crate::semantic::analyzer::{Analyzer, WaitingCheck};
use crate::semantic::calls::VerbSignature;
use crate::semantic::calls::shapes::expression_span;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-VIEW-0057, REQ-VIEW-0059: an `abs` return has exactly one non-scalar `abs` source parameter.
    /// REQ-VIEW-0061: two or more are rejected. REQ-VIEW-0064: a local or mixed origin is rejected.
    /// REQ-VIEW-0093: a view made by `raw_slice` is returned under the same rule.
    pub(in crate::semantic) fn validate_abs_return(
        &mut self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        self.reject_kept_bits(expression)?;
        let origin = self.viewed_by(expression);
        let carried = origin.carried();
        if carried.is_none() {
            return self.validate_returned_origin(&origin, expression);
        }
        let value = expression.clone();
        self.wait_for_loop(origin, WaitingCheck::Returned { value });
        Ok(())
    }

    /// [`Analyzer::validate_abs_return`] of a view of `origin`.
    pub(in crate::semantic) fn validate_returned_origin(
        &self,
        origin: &Origin,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let error = |reason: &str| {
            let kind = SemanticErrorKind::InvalidAbsReturnOrigin { reason: reason.to_owned() };
            Err(SemanticError { kind, span: expression_span(expression) })
        };
        let [parameter] = self.view_sources.as_slice() else { return error(ONE_SOURCE) };
        let roots = origin.roots().collect::<Vec<_>>();
        match roots.as_slice() {
            [OriginRoot::Parameter(found)] if found == parameter => Ok(()),
            [OriginRoot::Parameter(_)] => {
                error("the returned view does not preserve its abs parameter origin")
            }
            [] | [OriginRoot::Binding(_) | OriginRoot::Temporary(_)] => {
                error("the returned view has no abs parameter origin")
            }
            [OriginRoot::Handed(_)] => error("the returned view has an unknown origin"),
            _ => error("the returned view has multiple origins"),
        }
    }
}

const ONE_SOURCE: &str = "an abs return requires exactly one non-scalar abs parameter";

/// Whether a view of an `abs` parameter of this type can be returned.
/// REQ-VIEW-0060
pub(super) fn is_view_source(parameter_type: &TypeName) -> bool {
    !matches!(parameter_type.name.as_str(), "Int" | "Bool" | "String")
}

/// REQ-VIEW-0057, REQ-VIEW-0060: the instance of a generic verb that the call at `call` reaches
/// returns a view of its one `abs` parameter that is no scalar, like a verb that writes its types.
pub(in crate::semantic) fn validate_instance_view(
    signature: &VerbSignature,
    call: SourceSpan,
) -> Result<(), SemanticError> {
    let sources =
        signature.params.iter().filter(|(_, role, ty)| *role == Role::Abs && is_view_source(ty));
    if signature.return_access != Some(ReturnAccess::Abs) || sources.count() == 1 {
        return Ok(());
    }
    let kind = SemanticErrorKind::InvalidAbsReturnOrigin { reason: ONE_SOURCE.to_owned() };
    Err(SemanticError { kind, span: call })
}
