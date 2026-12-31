//! The verbs that the language performs, as the standard library declares them
//! with `meta intrinsic("<name>")` (ADR-0134).
//!
//! The declaration tells a caller what the action does to each participant, so
//! it is checked against what the language does. A call of the verb is then
//! checked like the call of any verb, and code generation performs the action.

use crate::ast::{
    BOXED_TYPE_NAME, DeclarationIdentity, Effect, EnumPayload, ExternalVerbDecl, GenericParamKind,
    IntrinsicVerb, MetaAttribute, ReturnAccess, Role, TypeName,
};

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{IntrinsicDeclarationError, SemanticError, SemanticErrorKind};

/// The package whose declarations the compiler owns; no other package takes the name.
const STANDARD_LIBRARY: &str = "std";

impl Analyzer {
    /// Checks the declaration of an intrinsic verb in the module that declares it.
    /// REQ-TYPE-0045: the module is one of the standard library (`E1167`).
    /// REQ-TYPE-0046: the declaration says what the language performs (`E1168`).
    pub(in crate::semantic) fn validate_intrinsic_declaration(
        &self,
        verb: &ExternalVerbDecl,
    ) -> Result<(), SemanticError> {
        let Some(intrinsic) = verb.intrinsic().filter(|_| !verb.module_import) else {
            return Ok(());
        };
        let rejected =
            |error| SemanticError { kind: SemanticErrorKind::Intrinsic(error), span: verb.span };
        if !is_declared_by_standard_library(verb) {
            let verb = verb.name.clone();
            return Err(rejected(IntrinsicDeclarationError::OutsideStandardLibrary { verb }));
        }
        let mismatch = match intrinsic {
            IntrinsicVerb::Box => self.box_mismatch(verb),
        };
        let mismatch =
            mismatch.map(|part| IntrinsicDeclarationError::SignatureMismatch { intrinsic, part });
        mismatch.map_or(Ok(()), |error| Err(rejected(error)))
    }

    /// The part of `verb` that is not what the language performs for `box`
    /// (REQ-STD-0018): `verb box[T](dat value: T) -> Result[Boxed[T], E]` with the effect
    /// `allocation`, where `E` is an enum whose one variant `AllocationFailure` has no payload.
    fn box_mismatch(&self, verb: &ExternalVerbDecl) -> Option<&'static str> {
        let contents = match verb.generic_parameters.as_slice() {
            [contents]
                if contents.kind == GenericParamKind::Type
                    && contents.bound.is_none()
                    && contents.bounds.is_empty() =>
            {
                contents.name.as_str()
            }
            _ => return Some("the type parameters"),
        };
        let names_contents = |type_name: &TypeName| {
            type_name.name == contents
                && type_name.arguments.is_empty()
                && type_name.reference_role.is_none()
        };
        match verb.params.as_slice() {
            [value]
                if value.name == "value"
                    && value.role == Role::Dat
                    && value.dispatch == crate::ast::DispatchMode::Static
                    && names_contents(&value.ty) => {}
            _ => return Some("the parameters"),
        }
        if !self.returns_box_of(verb, names_contents) {
            return Some("the results");
        }
        let performed = |attribute: &MetaAttribute| {
            matches!(
                attribute,
                MetaAttribute::Intrinsic(_) | MetaAttribute::Effect(Effect::Allocation)
            )
        };
        let allocates = verb.metadata.contains(&MetaAttribute::Effect(Effect::Allocation));
        (!allocates || !verb.metadata.iter().all(performed)).then_some("the attributes")
    }

    /// Whether `verb` returns `Result[Boxed[T], E]`, where `names_contents` tells `T` and `E` is
    /// an enum whose one variant `AllocationFailure` has no payload.
    fn returns_box_of(
        &self,
        verb: &ExternalVerbDecl,
        names_contents: impl Fn(&TypeName) -> bool,
    ) -> bool {
        let Some(returned) = &verb.return_type else { return false };
        let [owner, error] = returned.ty.arguments.as_slice() else { return false };
        let is_builtin = |type_name: &TypeName, name: &str| {
            type_name.name == name
                && matches!(
                    type_name.resolved_identity(),
                    Some(DeclarationIdentity::Builtin { .. })
                )
        };
        returned.access == ReturnAccess::Owned
            && is_builtin(&returned.ty, "Result")
            && is_builtin(owner, BOXED_TYPE_NAME)
            && owner.arguments.iter().all(names_contents)
            && self.enum_types.get(&error.name).is_some_and(|definition| {
                matches!(
                    definition.variants.as_slice(),
                    [variant]
                        if variant.name == "AllocationFailure"
                            && variant.payload == EnumPayload::Unit
                )
            })
    }
}

/// Whether the standard library declares `verb`.
fn is_declared_by_standard_library(verb: &ExternalVerbDecl) -> bool {
    let identity = verb.identity.map(crate::ast::DeclarationId::identity);
    identity.and_then(DeclarationIdentity::declared_package) == Some(STANDARD_LIBRARY)
}
