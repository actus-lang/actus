use crate::ast::{
    DispatchMode, GenericParam, OwnerBody, Param, Program, ReturnType, Role, TopLevelDecl,
};

use super::super::analyzer::Analyzer;
use super::super::calls::VerbSignature;
use super::super::errors::{DeclaredPlace, ReservedName, SemanticError, SemanticErrorKind};
use crate::semantic::resolutions::CallableId;

struct SignatureRegistration<'a> {
    name: &'a str,
    params: &'a [Param],
    return_type: Option<&'a ReturnType>,
    generic_parameters: &'a [GenericParam],
    span: crate::lexer::SourceSpan,
    signature: VerbSignature,
    imported: bool,
}

impl Analyzer {
    pub(super) fn register_declarations(&mut self, program: &Program) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            self.register_declaration(declaration)?;
        }
        Ok(())
    }

    fn register_declaration(&mut self, declaration: &TopLevelDecl) -> Result<(), SemanticError> {
        match declaration {
            TopLevelDecl::Verb(verb) => self.register_signature(SignatureRegistration {
                name: &verb.name,
                params: &verb.params,
                return_type: verb.return_type.as_ref(),
                generic_parameters: &verb.generic_parameters,
                span: verb.span,
                signature: verb.signature(),
                imported: false,
            }),
            TopLevelDecl::ExternalVerb(verb) => {
                self.register_signature(SignatureRegistration {
                    name: &verb.name,
                    params: &verb.params,
                    return_type: verb.return_type.as_ref(),
                    generic_parameters: &verb.generic_parameters,
                    span: verb.span,
                    signature: verb.signature(),
                    imported: verb.module_import,
                })?;
                self.validate_intrinsic_declaration(verb)
            }
            _ => Ok(()),
        }
    }

    /// REQ-CLEAN-0009: a free verb named `drop` is reserved and rejected with `E1022`.
    fn register_signature(
        &mut self,
        registration: SignatureRegistration<'_>,
    ) -> Result<(), SemanticError> {
        self.validate_signature_types(
            registration.name,
            (registration.params, registration.return_type),
            registration.generic_parameters,
        )?;
        if super::super::intrinsics::is_reserved_name(registration.name) {
            return Err(SemanticError {
                kind: reserved_name_kind(registration.name, registration.params),
                span: registration.span,
            });
        }
        if names_constructor(registration.name) {
            let name = ReservedName::Constructor(registration.name.to_owned());
            let kind = SemanticErrorKind::ReservedName(name);
            return Err(SemanticError { kind, span: registration.span });
        }
        if let Some(existing) = self.signatures.get(registration.name) {
            if equivalent_signature(existing, &registration.signature) {
                let (existing_imported, existing_span) = self.signature_origins[registration.name];
                if (registration.imported && existing_imported)
                    || (registration.imported != existing_imported
                        && existing_span == registration.span)
                {
                    return Ok(());
                }
            }
            return Err(SemanticError {
                kind: SemanticErrorKind::DuplicateVerbName { name: registration.name.to_owned() },
                span: registration.span,
            });
        }
        let given = registration.signature.type_arguments.iter();
        let given = given.map(|given| self.compared_type(given)).collect();
        self.callees.declare_verb(&registration.signature, given);
        self.signatures.insert(registration.name.to_owned(), registration.signature);
        self.signature_origins
            .insert(registration.name.to_owned(), (registration.imported, registration.span));
        if !registration.imported {
            self.local_signatures.insert(registration.name.to_owned());
        } else {
            self.imported_signatures.insert(registration.name.to_owned());
        }
        Ok(())
    }

    /// Judges the types that the declaration of the verb `name` writes, of its parameters and of its
    /// result: those of a verb of the program, of a C function and of a verb of a `perform` alike.
    /// REQ-TYPE-0098
    pub(in crate::semantic) fn validate_signature_types(
        &mut self,
        name: &str,
        (params, return_type): (&[Param], Option<&ReturnType>),
        generic_parameters: &[GenericParam],
    ) -> Result<(), SemanticError> {
        let generic_owner = (!generic_parameters.is_empty()).then(|| name.to_owned());
        let previous_owner = std::mem::replace(&mut self.current_generic_owner, generic_owner);
        let result = self.with_generic_scope(generic_parameters, |analyzer| {
            for parameter in params {
                analyzer.validate_dynamic_parameter(parameter)?;
                if parameter.dispatch == DispatchMode::Static {
                    analyzer.reject_void_declaration(&parameter.ty, || {
                        DeclaredPlace::Parameter(parameter.name.clone())
                    })?;
                    analyzer.validate_type_reference(&parameter.ty)?;
                }
            }
            if let Some(return_type) = return_type {
                analyzer.validate_type_reference(&return_type.ty)?;
            }
            Ok(())
        });
        self.current_generic_owner = previous_owner;
        result
    }

    /// REQ-CG-0050: each verb and each method of a `perform` of this program is judged as the
    /// owner of its nodes, the verbs first and the methods after them.
    pub(super) fn analyze_verbs(&mut self, program: &Program) -> Result<(), SemanticError> {
        for owner in program.owners() {
            let OwnerBody::Verb(verb) = owner.body else { continue };
            let parameters = verb.generic_parameters.clone();
            self.current_generic_owner = (!parameters.is_empty()).then(|| verb.name.clone());
            self.current_generic_owner_verb = verb.identity.filter(|_| !parameters.is_empty());
            self.instance_gives_void = verb.gives_void();
            self.void_participants =
                verb.instance.as_ref().map(|made| made.void_values.clone()).unwrap_or_default();
            self.current_callable = CallableId::of_verb(verb.identity, verb.instance.as_ref());
            self.open_judged_body();
            self.open_written_verb(verb);
            let result = self.judge_owner(&owner, |analyzer| {
                analyzer
                    .with_generic_scope(&parameters, |analyzer| analyzer.analyze_verb_body(verb))
            });
            self.current_generic_owner = None;
            self.current_generic_owner_verb = None;
            self.instance_gives_void = false;
            self.void_participants.clear();
            self.close_written_verb();
            result?;
        }
        for owner in program.owners() {
            let OwnerBody::Method { perform, method } = owner.body else { continue };
            if perform.module_import {
                continue;
            }
            let performer = self.performer(&perform.target);
            self.current_callable = performer
                .and_then(|performer| CallableId::performed(perform, &method.name, performer));
            self.open_judged_body();
            self.judge_owner(&owner, |analyzer| analyzer.analyze_verb_body(method))?;
        }
        self.current_callable = None;
        self.judged_before = None;
        Ok(())
    }
}

fn equivalent_signature(left: &VerbSignature, right: &VerbSignature) -> bool {
    left.params == right.params
        && left.dynamic_params == right.dynamic_params
        && left.return_type_name == right.return_type_name
        && left.return_access == right.return_access
        && left.must_use == right.must_use
        && left.effects == right.effects
        && left.deterministic == right.deterministic
        && left.realtime == right.realtime
        && left.bounded == right.bounded
        && left.generic_parameters == right.generic_parameters
        && left.intrinsic == right.intrinsic
}

/// Whether a call `name(..)` constructs a participant of the language, so that no verb has the name:
/// `Ok` and `Err` make a `Result`, and `Array[..]` and `Arena[..]` a value of that type.
/// REQ-TYPE-0092
fn names_constructor(name: &str) -> bool {
    matches!(name, "Ok" | "Err" | "Array" | "Arena")
}

/// Builds the E1022 kind for a verb declared with a reserved name. A free
/// `drop` carries the type of its single `ins self` parameter so the message
/// can show the one cleanup form, `perform Drop for T`.
fn reserved_name_kind(name: &str, params: &[Param]) -> SemanticErrorKind {
    if name != "drop" {
        return SemanticErrorKind::ReservedIntrinsicName { name: name.to_owned() };
    }
    let cleanup_type = match params {
        [only] if only.role == Role::Ins && only.name == "self" => Some(only.ty.name.clone()),
        _ => None,
    };
    SemanticErrorKind::ReservedName(ReservedName::Drop { cleanup_type })
}
