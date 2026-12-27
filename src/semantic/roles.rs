use std::collections::BTreeSet;

use crate::ast::{
    DeclarationIdentity, Effect, Param, PerformDecl, RoleDecl, RoleMethod, TopLevelDecl, TypeId,
    TypeName, primitive_type,
};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, type_contains_float};
use super::dynamic::role_method_signature;
use super::errors::{
    BoxedFormError, DeclaredPlace, RoleMethodError, SemanticError, SemanticErrorKind,
};
use super::types::canonical_type_name;

/// Where a performance is written: the type as its unit names it, the module of the program that
/// holds a copy of the performance (`None` for a declaration of the program itself) and its span.
/// REQ-TYPE-0028
#[derive(Clone)]
pub(super) struct WrittenPerformance {
    pub(super) target: String,
    module: Option<String>,
    span: SourceSpan,
}

impl Analyzer {
    pub(super) fn register_roles(
        &mut self,
        program: &crate::ast::Program,
    ) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Role(role) = declaration else { continue };
            self.declared_types.declare(role.identity, &role.name);
            if self.role_types.insert(role.name.clone(), role.clone()).is_some() {
                return Err(role_error(
                    SemanticErrorKind::DuplicateRoleName { name: role.name.clone() },
                    role.span,
                ));
            }
        }
        Ok(())
    }

    pub(super) fn validate_role_declarations(&mut self) -> Result<(), SemanticError> {
        let mut roles = self.role_types.values().cloned().collect::<Vec<_>>();
        roles.sort_by_key(|role| role.span.start);
        for role in &roles {
            self.validate_role_methods(role)?;
        }
        Ok(())
    }

    fn validate_role_methods(&mut self, role: &RoleDecl) -> Result<(), SemanticError> {
        let mut names = BTreeSet::new();
        for method in &role.methods {
            if !names.insert(method.name.clone()) {
                return Err(role_error(
                    SemanticErrorKind::DuplicateRoleMethod {
                        role: role.name.clone(),
                        method: method.name.clone(),
                    },
                    method.span,
                ));
            }
            self.validate_role_method(role, method)?;
        }
        Ok(())
    }

    fn validate_role_method(
        &mut self,
        role: &RoleDecl,
        method: &RoleMethod,
    ) -> Result<(), SemanticError> {
        if method.params.first().is_none_or(|parameter| parameter.name != "self") {
            return Err(role_error(
                SemanticErrorKind::InvalidRoleReceiver {
                    role: role.name.clone(),
                    method: method.name.clone(),
                },
                method.span,
            ));
        }
        for (index, parameter) in method.params.iter().enumerate() {
            self.validate_dynamic_parameter(parameter)?;
            self.validate_role_parameter(role, method, index, parameter)?;
        }
        if let Some(return_type) = &method.return_type {
            self.validate_type_reference(&return_type.ty)?;
        }
        if method
            .metadata
            .iter()
            .any(|attribute| matches!(attribute, crate::ast::MetaAttribute::Deterministic))
            && (method.params.iter().any(|parameter| type_contains_float(&parameter.ty))
                || method
                    .return_type
                    .as_ref()
                    .is_some_and(|return_type| type_contains_float(&return_type.ty)))
        {
            return Err(role_error(SemanticErrorKind::DeterministicFloatingPoint, method.span));
        }
        Ok(())
    }

    /// REQ-TYPE-0032: the receiver `self` of a role declaration is written `self: Self`; a type
    /// written there is rejected with `E1163`. A `perform` writes the type it is for.
    fn validate_role_parameter(
        &mut self,
        role: &RoleDecl,
        method: &RoleMethod,
        index: usize,
        parameter: &Param,
    ) -> Result<(), SemanticError> {
        if parameter.dispatch != crate::ast::DispatchMode::Static {
            return Ok(());
        }
        if parameter.ty.name == "Self" && (index != 0 || !parameter.ty.arguments.is_empty()) {
            return Err(role_error(
                SemanticErrorKind::InvalidRoleReceiver {
                    role: role.name.clone(),
                    method: method.name.clone(),
                },
                parameter.span,
            ));
        }
        if parameter.name == "self" && parameter.ty.name != "Self" {
            return Err(role_error(
                SemanticErrorKind::RoleMethod(RoleMethodError::ConcreteReceiver {
                    role: role.name.clone(),
                    method: method.name.clone(),
                    found: parameter.ty.to_string(),
                }),
                parameter.span,
            ));
        }
        if parameter.ty.name != "Self" {
            self.reject_void_declaration(&parameter.ty, || {
                DeclaredPlace::Parameter(parameter.name.clone())
            })?;
            self.validate_type_reference(&parameter.ty)?;
        }
        Ok(())
    }

    pub(super) fn validate_performances(
        &mut self,
        program: &crate::ast::Program,
    ) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Perform(perform) = declaration else { continue };
            self.validate_performance(perform)?;
        }
        Ok(())
    }

    fn validate_performance(&mut self, perform: &PerformDecl) -> Result<(), SemanticError> {
        if perform.is_drop_contract() {
            return self.validate_drop_performance(perform);
        }
        let role_name = &perform.role_name;
        let Some(role) = self.role_types.get(role_name).cloned() else {
            return Err(role_error(
                SemanticErrorKind::UnknownRole { name: perform.role_name.clone() },
                perform.span,
            ));
        };
        self.validate_type_reference(&perform.target)?;
        self.register_performance(perform, role_name)?;
        self.validate_performance_methods(&role, perform)?;
        self.register_performed_methods(perform, role_name);
        Ok(())
    }

    /// The type `target` as the performances of the program know it: the declaration that it names
    /// and what each of its type arguments holds. How the participant itself is held is no part of
    /// it.
    /// REQ-TYPE-0089
    pub(in crate::semantic) fn performer(&self, target: &TypeName) -> Option<TypeId> {
        self.compared_type(target).map(|held| held.ty)
    }

    /// REQ-TYPE-0028: a role is performed for a type once. A second performance of the same role
    /// (by identity) for the same type (by identity), in this file or in another module, would
    /// define the one action of that participant twice, so the dispatch would be ambiguous.
    fn register_performance(
        &mut self,
        perform: &PerformDecl,
        role_name: &str,
    ) -> Result<(), SemanticError> {
        let Some(performer) = self.performer(&perform.target) else { return Ok(()) };
        let key = (role_name.to_owned(), performer);
        let written = WrittenPerformance {
            target: canonical_type_name(&perform.target),
            module: perform.provider_module.clone(),
            span: perform.span,
        };
        let Some(first) = self.performances.get(&key).cloned() else {
            self.performances.insert(key, written);
            return Ok(());
        };
        if first.span == written.span {
            // The same declaration, reached twice.
            return Ok(());
        }
        // The program's own performance is the one reported when the other is a module's.
        let (first, second) = match (&first.module, &written.module) {
            (None, Some(_)) => (written, first),
            _ => (first, written),
        };
        let reported = if second.module.is_none() { second.span } else { first.span };
        Err(role_error(
            SemanticErrorKind::DuplicatePerformance(Box::new(
                crate::semantic::DuplicatePerformance {
                    role: key.0,
                    target: first.target,
                    first_module: first.module,
                    second_module: second.module,
                    first_span: first.span,
                },
            )),
            reported,
        ))
    }

    fn validate_performance_methods(
        &self,
        role: &RoleDecl,
        perform: &PerformDecl,
    ) -> Result<(), SemanticError> {
        let mut methods = BTreeSet::new();
        self.validate_unique_performance_methods(perform, &mut methods)?;
        for required in &role.methods {
            let Some(implementation) =
                perform.methods.iter().find(|method| method.name == required.name)
            else {
                return Err(role_error(
                    SemanticErrorKind::MissingRoleMethod {
                        role: perform.role_name.clone(),
                        method: required.name.clone(),
                    },
                    perform.span,
                ));
            };
            if !self.method_matches(required, implementation) {
                return Err(role_error(
                    SemanticErrorKind::RoleMethod(RoleMethodError::Mismatch {
                        role: perform.role_name.clone(),
                        method: required.name.clone(),
                    }),
                    implementation.span,
                ));
            }
            self.validate_performed_receiver(perform, implementation)?;
            let expected = role_method_signature(required).effects;
            let found = implementation.signature().effects;
            if !effects_within_role_contract(&expected, &found) {
                return Err(role_error(
                    SemanticErrorKind::RoleMethod(RoleMethodError::EffectMismatch {
                        role: perform.role_name.clone(),
                        method: required.name.clone(),
                        expected,
                        found,
                    }),
                    implementation.span,
                ));
            }
            self.validate_capability_method(required, implementation, &perform.role_name)?;
            self.validate_realtime_method(required, implementation, &perform.role_name)?;
            self.validate_deterministic_method(required, implementation, &perform.role_name)?;
            self.validate_must_use_method(required, implementation, &perform.role_name)?;
        }
        Ok(())
    }

    /// REQ-TYPE-0032, REQ-TYPE-0089: the receiver of a performed method is written with the type
    /// that the `perform` is for, and holds what that type holds.
    fn validate_performed_receiver(
        &self,
        perform: &PerformDecl,
        method: &crate::ast::VerbDecl,
    ) -> Result<(), SemanticError> {
        let receiver = method.params.first().filter(|parameter| parameter.name == "self");
        let Some(receiver) = receiver else { return Ok(()) };
        if self.performer(&receiver.ty) == self.performer(&perform.target) {
            return Ok(());
        }
        Err(role_error(
            SemanticErrorKind::RoleMethod(RoleMethodError::PerformedReceiver {
                role: perform.role_name.clone(),
                method: method.name.clone(),
                target: perform.target.spelling(),
                found: receiver.ty.spelling(),
            }),
            receiver.span,
        ))
    }

    fn validate_capability_method(
        &self,
        required: &RoleMethod,
        implementation: &crate::ast::VerbDecl,
        role: &str,
    ) -> Result<(), SemanticError> {
        let expected = role_method_signature(required).capabilities;
        let found = implementation.signature().capabilities;
        if capabilities_within_role_contract(&expected, &found) {
            return Ok(());
        }
        Err(role_error(
            SemanticErrorKind::RoleMethod(RoleMethodError::CapabilityMismatch {
                role: role.to_owned(),
                method: required.name.clone(),
                expected,
                found,
            }),
            implementation.span,
        ))
    }

    fn validate_realtime_method(
        &self,
        required: &crate::ast::RoleMethod,
        implementation: &crate::ast::VerbDecl,
        role: &str,
    ) -> Result<(), SemanticError> {
        if role_method_signature(required).realtime && !implementation.signature().realtime {
            return Err(role_error(
                SemanticErrorKind::RoleMethod(RoleMethodError::RealtimeMismatch {
                    role: role.to_owned(),
                    method: required.name.clone(),
                }),
                implementation.span,
            ));
        }
        Ok(())
    }

    fn validate_deterministic_method(
        &self,
        required: &crate::ast::RoleMethod,
        implementation: &crate::ast::VerbDecl,
        role: &str,
    ) -> Result<(), SemanticError> {
        if role_method_signature(required).deterministic
            && !implementation.signature().deterministic
        {
            return Err(role_error(
                SemanticErrorKind::RoleMethod(RoleMethodError::DeterministicMismatch {
                    role: role.to_owned(),
                    method: required.name.clone(),
                }),
                implementation.span,
            ));
        }
        Ok(())
    }

    fn validate_must_use_method(
        &self,
        required: &RoleMethod,
        implementation: &crate::ast::VerbDecl,
        role: &str,
    ) -> Result<(), SemanticError> {
        let expected = role_method_signature(required).must_use;
        let found = implementation.signature().must_use;
        if expected == found {
            return Ok(());
        }
        Err(role_error(
            SemanticErrorKind::RoleMethod(RoleMethodError::MustUseMismatch {
                role: role.to_owned(),
                method: required.name.clone(),
                expected,
                found,
            }),
            implementation.span,
        ))
    }

    fn validate_unique_performance_methods(
        &self,
        perform: &PerformDecl,
        names: &mut BTreeSet<String>,
    ) -> Result<(), SemanticError> {
        for method in &perform.methods {
            if !names.insert(method.name.clone()) {
                return Err(role_error(
                    SemanticErrorKind::DuplicateRoleMethod {
                        role: perform.role_name.clone(),
                        method: method.name.clone(),
                    },
                    method.span,
                ));
            }
        }
        Ok(())
    }

    fn register_performed_methods(&mut self, perform: &PerformDecl, role: &str) {
        let Some(performer) = self.performer(&perform.target) else { return };
        for method in &perform.methods {
            let key = (performer, method.name.clone());
            let roles = self.performance_methods.entry(key).or_default();
            roles.insert(role.to_owned(), method.signature());
        }
    }

    /// REQ-CLEAN-0007: registers the cleanup contract of a type. REQ-CLEAN-0008: the contract is
    /// `verb drop(ins self: T)` and nothing else. REQ-CLEAN-0094, REQ-STD-0025: the language says
    /// how a value of one of its types ends.
    fn validate_drop_performance(&mut self, perform: &PerformDecl) -> Result<(), SemanticError> {
        if let Some(contents) = perform.target.boxed_contents() {
            let contents = contents.to_string();
            let kind = SemanticErrorKind::Boxed(BoxedFormError::DropContract { contents });
            return Err(role_error(kind, perform.target.span));
        }
        if matches!(perform.target.resolved_identity(), Some(DeclarationIdentity::Builtin { .. }))
            || primitive_type(&perform.target.name).is_some()
        {
            let type_name = perform.target.to_string();
            let kind =
                SemanticErrorKind::RoleMethod(RoleMethodError::LanguageDropContract { type_name });
            return Err(role_error(kind, perform.target.span));
        }
        let Some(method) = perform.methods.iter().find(|method| method.name == "drop") else {
            return Err(role_error(
                SemanticErrorKind::MissingRoleMethod {
                    role: "Drop".to_owned(),
                    method: "drop".to_owned(),
                },
                perform.span,
            ));
        };
        let valid = method.params.len() == 1
            && method.params[0].role == crate::ast::Role::Ins
            && method.params[0].name == "self"
            && method.return_type.is_none();
        if !valid {
            return Err(role_error(
                SemanticErrorKind::RoleMethod(RoleMethodError::Mismatch {
                    role: "Drop".to_owned(),
                    method: "drop".to_owned(),
                }),
                method.span,
            ));
        }
        self.validate_performed_receiver(perform, method)?;
        self.drop_contracts.extend(self.performer(&perform.target));
        self.register_performed_methods(perform, "Drop");
        Ok(())
    }

    /// Whether the performed method `implementation` has the parameters and the result of `required`,
    /// the method that the role declares: a caller that knows the role alone hands over and
    /// receives what the role says.
    /// REQ-TYPE-0090
    fn method_matches(&self, required: &RoleMethod, implementation: &crate::ast::VerbDecl) -> bool {
        required.name == implementation.name
            && required.params.len() == implementation.params.len()
            && required.params.iter().zip(&implementation.params).enumerate().all(
                |(index, (left, right))| {
                    left.role == right.role
                        && left.dispatch == right.dispatch
                        && left.name == right.name
                        && (index == 0 || self.holds_the_same(&left.ty, &right.ty))
                },
            )
            && required.return_type.as_ref().zip(implementation.return_type.as_ref()).map_or(
                required.return_type.is_none() && implementation.return_type.is_none(),
                |(left, right)| {
                    left.access == right.access && self.holds_the_same(&left.ty, &right.ty)
                },
            )
            && implementation.params.first().is_some_and(|parameter| parameter.name == "self")
    }

    /// Whether a performed method writes the type `performed` where its role writes `declared`: one
    /// declaration, whose type arguments hold the same at every depth.
    /// REQ-TYPE-0090
    fn holds_the_same(&self, declared: &TypeName, performed: &TypeName) -> bool {
        self.compared_type(declared)
            .is_some_and(|declared| self.compared_type(performed) == Some(declared))
    }
}

fn effects_within_role_contract(contract: &[Effect], implementation: &[Effect]) -> bool {
    implementation.iter().all(|effect| contract.contains(effect))
}

fn capabilities_within_role_contract(
    contract: &[crate::ast::Capability],
    implementation: &[crate::ast::Capability],
) -> bool {
    implementation.iter().all(|capability| contract.contains(capability))
}

fn role_error(kind: SemanticErrorKind, span: SourceSpan) -> SemanticError {
    SemanticError { kind, span }
}
