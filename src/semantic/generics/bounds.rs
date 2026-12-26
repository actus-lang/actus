//! The type parameters of a generic declaration and their bounds: the scope that knows them, and
//! whether the arguments given to them meet the bounds.

use crate::ast::{GenericParam, GenericParamKind, PrimitiveType, TypeName, primitive_type};

use super::analyzer::Analyzer;
use super::arity_error;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    pub(in crate::semantic) fn with_generic_scope<T>(
        &mut self,
        parameters: &[GenericParam],
        validate: impl FnOnce(&mut Analyzer) -> Result<T, SemanticError>,
    ) -> Result<T, SemanticError> {
        let previous = parameters
            .iter()
            .map(|parameter| {
                (parameter.name.clone(), self.generic_bounds.get(&parameter.name).cloned())
            })
            .collect::<Vec<_>>();
        for parameter in parameters {
            let bounds = parameter_bounds(parameter)
                .into_iter()
                .map(canonical_type_name)
                .collect::<Vec<_>>();
            self.generic_bounds.insert(parameter.name.clone(), bounds);
        }
        self.generic_scopes
            .push(parameters.iter().map(|parameter| parameter.name.clone()).collect());
        self.const_generic_scopes.push(
            parameters
                .iter()
                .filter(|parameter| matches!(parameter.kind, GenericParamKind::Const { .. }))
                .map(|parameter| parameter.name.clone())
                .collect(),
        );
        let result = self.validate_generic_bounds(parameters).and_then(|()| validate(self));
        self.generic_scopes.pop();
        self.const_generic_scopes.pop();
        for (name, bound) in previous {
            match bound {
                Some(bound) => {
                    self.generic_bounds.insert(name, bound);
                }
                None => {
                    self.generic_bounds.remove(&name);
                }
            }
        }
        result
    }

    fn validate_generic_bounds(&self, parameters: &[GenericParam]) -> Result<(), SemanticError> {
        for parameter in parameters {
            if let GenericParamKind::Const { domain } = &parameter.kind {
                if domain.name != "Usize" || !domain.arguments.is_empty() {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::GenericConstraintMismatch {
                            parameter: parameter.name.clone(),
                            constraint: "Usize".to_owned(),
                            argument: domain.name.clone(),
                        },
                        span: domain.span,
                    });
                }
                continue;
            }
            for bound in parameter_bounds(parameter) {
                if !bound.arguments.is_empty() {
                    return Err(arity_error(&bound.name, 0, bound.arguments.len(), bound.span));
                }
                if self.is_generic_parameter(&bound.name) {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::UnknownTypeParameter { name: bound.name.clone() },
                        span: bound.span,
                    });
                }
                if bound.name != "Numeric" && !self.role_types.contains_key(&bound.name) {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::UnknownRole { name: bound.name.clone() },
                        span: bound.span,
                    });
                }
            }
        }
        Ok(())
    }

    pub(in crate::semantic) fn validate_type_arguments(
        &self,
        parameters: &[GenericParam],
        arguments: &[TypeName],
    ) -> Result<(), SemanticError> {
        for (parameter, argument) in parameters.iter().zip(arguments) {
            if matches!(parameter.kind, GenericParamKind::Const { .. }) {
                let valid = argument.reference_role.is_none()
                    && argument.arguments.is_empty()
                    && (argument.name.parse::<usize>().is_ok()
                        || self.is_const_generic_parameter(&argument.name));
                if !valid {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::GenericConstraintMismatch {
                            parameter: parameter.name.clone(),
                            constraint: "Usize".to_owned(),
                            argument: canonical_type_name(argument),
                        },
                        span: argument.span,
                    });
                }
                continue;
            }
            for bound in parameter_bounds(parameter) {
                if !self.meets_bound(bound, argument) {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::GenericConstraintMismatch {
                            parameter: parameter.name.clone(),
                            constraint: bound.name.clone(),
                            argument: self.participant_name(argument),
                        },
                        span: argument.span,
                    });
                }
            }
        }
        Ok(())
    }
    /// REQ-TYPE-0042: whether `argument` performs the role `bound`. A type parameter performs the
    /// roles that bound it in the signature that declares it. In which role a participant takes
    /// part is not a property of its type, so a view performs what its type performs.
    fn meets_bound(&self, bound: &TypeName, argument: &TypeName) -> bool {
        if self.is_generic_parameter(&argument.name) {
            let declared = self.generic_bounds.get(&argument.name);
            return declared.is_some_and(|names| names.contains(&bound.name));
        }
        match bound.name.as_str() {
            "Numeric" => is_numeric_type(argument),
            role => self.performs_role(role, argument),
        }
    }

    pub(in crate::semantic) fn has_performance(&self, role: &str, target: &TypeName) -> bool {
        let target = TypeName { reference_role: None, ..target.clone() };
        self.performances.contains(&(role.to_owned(), canonical_type_name(&target)))
    }
}

fn parameter_bounds(parameter: &GenericParam) -> Vec<&TypeName> {
    if parameter.bounds.is_empty() {
        parameter.bound.iter().collect()
    } else {
        parameter.bounds.iter().collect()
    }
}

fn is_numeric_type(type_name: &TypeName) -> bool {
    type_name.arguments.is_empty()
        && (type_name.name == "Int"
            || matches!(
                primitive_type(&type_name.name),
                Some(PrimitiveType::Integer { .. } | PrimitiveType::Float { .. })
            ))
}
