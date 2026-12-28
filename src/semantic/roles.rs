use std::collections::BTreeSet;

use crate::ast::{
    DeclarationId, DeclarationIdentity, Effect, Param, PerformDecl, RoleDecl, RoleMethod,
    TopLevelDecl, TypeName, primitive_type,
};
use crate::lexer::SourceSpan;

use super::analyzer::{Analyzer, type_contains_float};
use super::dynamic::role_method_signature;
use super::errors::{
    BoxedFormError, DeclaredPlace, ReservedName, RoleMethodError, SemanticError, SemanticErrorKind,
};

impl Analyzer {
    pub(super) fn register_roles(
        &mut self,
        program: &crate::ast::Program,
    ) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Role(role) = declaration else { continue };
            if let Some(name) = name_of_a_language_role(role) {
                let name = ReservedName::Role(name.to_owned());
                return Err(role_error(SemanticErrorKind::ReservedName(name), role.span));
            }
            self.declared_types.declare(role.identity, &role.name);
            self.callees.declare_role(role);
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
        self.validate_further_types(perform, |name| {
            role.methods.iter().any(|declared| declared.name == name)
        })?;
        self.register_performed_methods(perform, role_name);
        Ok(())
    }

    /// Judges the types that a verb of `perform` writes which its role does not declare: `self` is
    /// the performer there too. A verb that the role declares has the types of the role. The verbs
    /// of an imported `perform` are judged in the module that writes them.
    /// REQ-TYPE-0098, REQ-TYPE-0101
    fn validate_further_types(
        &mut self,
        perform: &PerformDecl,
        is_declared: impl Fn(&str) -> bool,
    ) -> Result<(), SemanticError> {
        if perform.module_import {
            return Ok(());
        }
        let mut further = perform.methods.iter().filter(|method| !is_declared(&method.name));
        further.try_for_each(|method| {
            let types = (method.params.as_slice(), method.return_type.as_ref());
            self.validate_signature_types(&method.name, types, &[])?;
            self.validate_performed_receiver(perform, method)
        })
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

    /// REQ-TYPE-0032, REQ-TYPE-0089, REQ-TYPE-0101: the receiver of a verb of a `perform` is
    /// written with the type that the `perform` is for, and holds what that type holds.
    fn validate_performed_receiver(
        &self,
        perform: &PerformDecl,
        method: &crate::ast::VerbDecl,
    ) -> Result<(), SemanticError> {
        let receiver = method.params.iter().find(|parameter| parameter.name == "self");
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

    /// REQ-CLEAN-0007: registers the cleanup contract of a type. REQ-CLEAN-0008: the contract is
    /// `verb drop(ins self: T)` and nothing else. REQ-CLEAN-0094, REQ-STD-0025: the language says
    /// how a value of one of its types ends. REQ-CLEAN-0104: a type has one contract.
    /// REQ-CLEAN-0105: its target and its methods are judged as those of any performance.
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
        self.validate_type_reference(&perform.target)?;
        self.validate_unique_performance_methods(perform, &mut BTreeSet::new())?;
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
        self.validate_further_types(perform, |name| name == "drop")?;
        self.register_drop_contract(perform)?;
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

/// The name of `role` when the language declares a role of this name. `Drop` is the one: how an owner
/// ends is part of the language, so no unit gives the name another contract. The name is the one
/// that the module of the role declares, however another module writes it.
/// REQ-CLEAN-0106
fn name_of_a_language_role(role: &RoleDecl) -> Option<&str> {
    let declared = role.identity.and_then(DeclarationId::declaration_parts);
    let name = declared.map_or(role.name.as_str(), |(_, _, name)| name);
    (name == "Drop").then_some(name)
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
