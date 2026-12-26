use crate::ast::{DeclarationIdentity, GenericParam, GenericParamKind, TypeIdentity, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::arity_error;
use super::substitution::TypeSubstitution;
use crate::semantic::errors::{DeclaredPlace, SemanticError, SemanticErrorKind};
use crate::semantic::program_facts::{is_capacity, is_unsized_language_type};
use crate::semantic::types::canonical_type_name;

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
    pub(in crate::semantic) fn validate_type_reference(
        &mut self,
        type_name: &TypeName,
    ) -> Result<(), SemanticError> {
        self.validate_derived_type(type_name)?;
        self.validate_written_elements(type_name)
    }

    /// Checks a type that the analysis makes from the types that a program writes: the type of
    /// a parameter or of a result in one call of a generic verb, or of a payload that a pattern
    /// binds. What such a type gives an array is asked of the whole program, which knows the
    /// place that gives it (REQ-TYPE-0083).
    pub(in crate::semantic) fn validate_derived_type(
        &mut self,
        type_name: &TypeName,
    ) -> Result<(), SemanticError> {
        self.resolve_type_reference(type_name)?;
        self.record_generic_instances(type_name);
        self.record_held_type(type_name)
    }

    /// REQ-OWN-0122, REQ-TYPE-0083: an array that a program writes, at any depth of the written
    /// type, has a capacity that an array can have, and each element is a place, so its type is not
    /// `Void`.
    pub(in crate::semantic) fn validate_written_elements(
        &self,
        written: &TypeName,
    ) -> Result<(), SemanticError> {
        if written.is_language_type("Array")
            && let [element, capacity] = written.arguments.as_slice()
        {
            if self.capacity_value(capacity).is_some_and(|number| !is_capacity(number)) {
                return Err(array_capacity_error(capacity));
            }
            self.reject_void_declaration(element, || DeclaredPlace::Elements)?;
        }
        written.arguments.iter().try_for_each(|argument| self.validate_written_elements(argument))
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
            .map(|(place, argument)| {
                if self.takes_a_number(type_name, place) {
                    Ok(ResolvedType::Concrete(argument.name.clone()))
                } else {
                    self.resolve_written_type(argument, sizes)
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ResolvedType::Applied { name: name.to_owned(), arguments })
    }

    /// Whether the argument at `place` of `type_name` is a number and no type: the one of a const
    /// parameter of a declared type, or the capacity of an array or an arena.
    pub(in crate::semantic) fn takes_a_number(&self, type_name: &TypeName, place: usize) -> bool {
        if type_name.is_language_type("Array") {
            return place == 1;
        }
        type_name.is_language_type("Arena")
            || self
                .named_type_parameters(&type_name.name)
                .and_then(|parameters| parameters.into_iter().nth(place))
                .is_some_and(|parameter| matches!(parameter.kind, GenericParamKind::Const { .. }))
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
        let value = self.capacity_value(capacity);
        let const_parameter = self.is_const_generic_parameter(&capacity.name);
        if capacity.reference_role.is_some()
            || !capacity.arguments.is_empty()
            || (!const_parameter && value.is_none())
        {
            return Err(array_capacity_error(capacity));
        }
        let resolved_element = self.resolve_written_type(element, sizes)?;
        let resolved_capacity =
            value.map_or_else(|| capacity.name.clone(), |value| value.to_string());
        Ok(ResolvedType::Applied {
            name: "Array".to_owned(),
            arguments: vec![resolved_element, ResolvedType::Concrete(resolved_capacity)],
        })
    }

    /// The number that is written as the capacity of an array: a literal or a constant of the type
    /// `Usize`. `None` for a const parameter, and for what is no number.
    fn capacity_value(&self, capacity: &TypeName) -> Option<u64> {
        if let Ok(value) = capacity.name.parse() {
            return Some(value);
        }
        if self.is_const_generic_parameter(&capacity.name) {
            return None;
        }
        self.constant_type(&capacity.name).filter(|ty| canonical_type_name(ty) == "Usize")?;
        let value = super::packs::evaluate_constant_name(
            &capacity.name,
            &self.constant_initializers,
            &mut Vec::new(),
        )?;
        u64::try_from(value).ok()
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
}

fn array_capacity_error(capacity: &TypeName) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidArrayCapacity { capacity: capacity.name.clone() },
        span: capacity.span,
    }
}

fn arena_capacity_error(span: SourceSpan, capacity: &str) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidArenaCapacity { capacity: capacity.to_owned() },
        span,
    }
}
