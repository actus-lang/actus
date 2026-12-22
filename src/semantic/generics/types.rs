use crate::ast::{
    DeclarationIdentity, GenericParam, GenericParamKind, PrimitiveType, TypeIdentity, TypeName,
    primitive_type,
};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::arity_error;
use super::substitution::TypeSubstitution;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::program_facts::is_unsized_language_type;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::semantic) enum ResolvedType {
    GenericParameter(String),
    Concrete(String),
    Applied { name: String, arguments: Vec<ResolvedType> },
}

/// Whether resolving a written type asks the element of each region in it for a fixed size
/// (REQ-TYPE-0052).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::semantic) enum ElementSizes {
    Unasked,
    Asked,
}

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

    pub(in crate::semantic) fn validate_type_reference(
        &mut self,
        type_name: &TypeName,
    ) -> Result<(), SemanticError> {
        self.resolve_type_reference(type_name)?;
        self.record_generic_instances(type_name);
        self.record_held_type(type_name)
    }

    /// REQ-TYPE-0052: a written type is checked as a type, whole, before the size of any
    /// element in it is asked: a fault in how any part of it is written is the one reported, and
    /// only a type that is well formed throughout is asked for the fixed sizes that its regions
    /// need (REQ-TYPE-0048).
    pub(crate) fn resolve_type_reference(
        &self,
        type_name: &TypeName,
    ) -> Result<ResolvedType, SemanticError> {
        self.resolve_written_type(type_name, ElementSizes::Unasked)?;
        self.resolve_written_type(type_name, ElementSizes::Asked)
    }

    /// Resolves `type_name` and every type written inside it. `sizes` says whether the element
    /// of a region is asked for a fixed size on the way (REQ-TYPE-0052).
    pub(in crate::semantic) fn resolve_written_type(
        &self,
        type_name: &TypeName,
        sizes: ElementSizes,
    ) -> Result<ResolvedType, SemanticError> {
        assert!(
            type_name.resolved.is_some(),
            "internal compiler error: type `{}` reached semantic analysis unresolved",
            type_name.name
        );
        self.reject_scalar_view_arguments(type_name)?;
        let name = type_name.name.as_str();
        match name {
            "Arena" => return self.resolve_arena_type(type_name),
            "Array" => return self.resolve_array_type(type_name, sizes),
            "Region" => return self.resolve_region_type(type_name, sizes),
            "VolatileAddress" | "VolatileWriteAddress" => {
                return self.resolve_volatile_address_type(type_name);
            }
            _ => {}
        }
        if let Some(boxed) = self.resolve_boxed_type(type_name, sizes) {
            return boxed;
        }
        if let Some(generic) = self.resolve_generic_parameter(type_name)? {
            return Ok(generic);
        }
        self.validate_named_type(type_name)?;

        if type_name.arguments.is_empty() {
            return Ok(ResolvedType::Concrete(name.to_owned()));
        }
        let parameters = self.named_type_parameters(name);
        if let Some(parameters) = &parameters {
            TypeSubstitution::for_type(name, parameters, &type_name.arguments, type_name.span)?;
            self.validate_type_arguments(parameters, &type_name.arguments)?;
            self.reject_scalar_view_instantiation(name, &type_name.arguments)?;
        }
        let arguments = type_name
            .arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| {
                if parameters.as_ref().and_then(|parameters| parameters.get(index)).is_some_and(
                    |parameter| matches!(parameter.kind, GenericParamKind::Const { .. }),
                ) {
                    Ok(ResolvedType::Concrete(argument.name.clone()))
                } else {
                    self.resolve_written_type(argument, sizes)
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ResolvedType::Applied { name: name.to_owned(), arguments })
    }

    fn resolve_arena_type(&self, type_name: &TypeName) -> Result<ResolvedType, SemanticError> {
        self.validate_arena_type(type_name)?;
        Ok(ResolvedType::Applied {
            name: type_name.name.clone(),
            arguments: vec![ResolvedType::Concrete(type_name.arguments[0].name.clone())],
        })
    }

    fn resolve_array_type(
        &self,
        type_name: &TypeName,
        sizes: ElementSizes,
    ) -> Result<ResolvedType, SemanticError> {
        if type_name.arguments.len() != 2 {
            return Err(arity_error("Array", 2, type_name.arguments.len(), type_name.span));
        }
        let element = &type_name.arguments[0];
        let capacity = &type_name.arguments[1];
        let parsed_capacity = capacity.name.parse::<u32>().ok();
        let const_parameter = self.is_const_generic_parameter(&capacity.name);
        let named_const_capacity = if parsed_capacity.is_none() && !const_parameter {
            self.constant_type(&capacity.name)
                .filter(|ty| canonical_type_name(ty) == "Usize")
                .and_then(|_| {
                    super::packs::evaluate_constant_name(
                        &capacity.name,
                        &self.constant_initializers,
                        &mut Vec::new(),
                    )
                })
                .and_then(|value| u32::try_from(value).ok())
        } else {
            None
        };
        if capacity.reference_role.is_some()
            || !capacity.arguments.is_empty()
            || (!const_parameter && parsed_capacity.is_none() && named_const_capacity.is_none())
            || parsed_capacity == Some(0)
            || named_const_capacity == Some(0)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArrayCapacity { capacity: capacity.name.clone() },
                span: capacity.span,
            });
        }
        let resolved_element = self.resolve_written_type(element, sizes)?;
        let resolved_capacity = named_const_capacity
            .map(|value| value.to_string())
            .unwrap_or_else(|| capacity.name.clone());
        Ok(ResolvedType::Applied {
            name: "Array".to_owned(),
            arguments: vec![resolved_element, ResolvedType::Concrete(resolved_capacity)],
        })
    }

    /// REQ-TYPE-0052: the element is checked as a type first, and it is asked whether its size
    /// is fixed (REQ-TYPE-0048) only when `sizes` asks, which is after the whole written type
    /// was found well formed.
    fn resolve_region_type(
        &self,
        type_name: &TypeName,
        sizes: ElementSizes,
    ) -> Result<ResolvedType, SemanticError> {
        if type_name.arguments.len() != 1 {
            return Err(arity_error("Region", 1, type_name.arguments.len(), type_name.span));
        }
        let element = &type_name.arguments[0];
        let resolved_element = self.resolve_written_type(element, sizes)?;
        if sizes == ElementSizes::Asked && is_unsized_language_type(element) {
            let name = canonical_type_name(element);
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidRegionElementType { element: name },
                span: element.span,
            });
        }
        Ok(ResolvedType::Applied { name: "Region".to_owned(), arguments: vec![resolved_element] })
    }

    fn resolve_generic_parameter(
        &self,
        type_name: &TypeName,
    ) -> Result<Option<ResolvedType>, SemanticError> {
        if !self.is_generic_parameter(&type_name.name) {
            return Ok(None);
        }
        if !type_name.arguments.is_empty() {
            return Err(arity_error(&type_name.name, 0, type_name.arguments.len(), type_name.span));
        }
        Ok(Some(ResolvedType::GenericParameter(type_name.name.clone())))
    }

    fn validate_named_type(&self, type_name: &TypeName) -> Result<(), SemanticError> {
        let name = type_name.name.as_str();
        if let Some(expected) =
            self.named_type_arity(name).filter(|_| !self.names_nothing(type_name))
        {
            if expected != type_name.arguments.len() {
                return Err(arity_error(name, expected, type_name.arguments.len(), type_name.span));
            }
            return Ok(());
        }
        let kind = if self.generic_scopes.iter().any(|scope| !scope.is_empty()) {
            SemanticErrorKind::UnknownTypeParameter { name: name.to_owned() }
        } else {
            SemanticErrorKind::UnknownType { name: name.to_owned() }
        };
        Err(SemanticError { kind, span: type_name.span })
    }

    /// Whether `type_name` was not found by the module that writes it, although the program holds
    /// a type of that name: one that this module does not import.
    fn names_nothing(&self, type_name: &TypeName) -> bool {
        let name = type_name.name.as_str();
        let declared = self
            .struct_types
            .get(name)
            .and_then(|definition| definition.identity)
            .or_else(|| self.enum_types.get(name)?.identity)
            .or_else(|| self.pack_types.get(name)?.identity);
        let unknown = type_name
            .resolved_identity()
            .is_some_and(|identity| matches!(identity, DeclarationIdentity::Unknown { .. }));
        unknown && declared.is_some()
    }

    fn named_type_arity(&self, name: &str) -> Option<usize> {
        if name == "VolatileAddress" {
            return Some(1);
        }
        if self.type_registry.is_known(name) {
            return Some(0);
        }
        self.struct_types
            .get(name)
            .map(|definition| definition.generic_parameters.len())
            .or_else(|| {
                self.enum_types.get(name).map(|definition| definition.generic_parameters.len())
            })
            .or_else(|| (name == "Arena").then_some(1))
            .or_else(|| self.pack_types.contains_key(name).then_some(0))
    }

    fn validate_arena_type(&self, type_name: &TypeName) -> Result<(), SemanticError> {
        let Some(capacity) = type_name.arguments.first() else {
            return Err(arena_capacity_error(type_name.span, "missing"));
        };
        if type_name.arguments.len() != 1
            || capacity.name.parse::<usize>().is_err()
            || capacity.name == "0"
            || !capacity.arguments.is_empty()
        {
            return Err(arena_capacity_error(capacity.span, &capacity.name));
        }
        Ok(())
    }

    fn named_type_parameters(&self, name: &str) -> Option<Vec<GenericParam>> {
        self.struct_types.get(name).map(|definition| definition.generic_parameters.clone()).or_else(
            || self.enum_types.get(name).map(|definition| definition.generic_parameters.clone()),
        )
    }

    fn record_generic_instances(&mut self, type_name: &TypeName) {
        for argument in &type_name.arguments {
            self.record_generic_instances(argument);
        }
        if type_name.arguments.is_empty()
            || self.is_generic_parameter(&type_name.name)
            || type_name.arguments.iter().any(|argument| self.contains_generic_parameter(argument))
        {
            return;
        }
        let Some(parameters) = self.named_type_parameters(&type_name.name) else { return };
        if parameters.is_empty() {
            return;
        }
        let canonical_key = canonical_type_name(type_name);
        self.generic_instances.insert(super::model::GenericInstance {
            name: type_name.name.clone(),
            arguments: type_name.arguments.clone(),
            identity: TypeIdentity::from_type_name(type_name),
            canonical_key,
            caller: None,
            call_span: type_name.span,
            verb: None,
            caller_verb: None,
        });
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
                    && (argument.name.parse::<usize>().is_ok_and(|value| value > 0)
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
}

impl Analyzer {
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

fn canonical_type_name(type_name: &TypeName) -> String {
    let role = type_name
        .reference_role
        .as_ref()
        .map(|role| match role {
            crate::ast::Role::Abs => "abs ",
            crate::ast::Role::Ins => "ins ",
            crate::ast::Role::Erg => "erg ",
            crate::ast::Role::Dat => "dat ",
        })
        .unwrap_or("");
    if type_name.arguments.is_empty() {
        return format!("{role}{}", type_name.name);
    }
    format!(
        "{role}{}[{}]",
        type_name.name,
        type_name.arguments.iter().map(canonical_type_name).collect::<Vec<_>>().join(",")
    )
}

fn arena_capacity_error(span: SourceSpan, capacity: &str) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidArenaCapacity { capacity: capacity.to_owned() },
        span,
    }
}
