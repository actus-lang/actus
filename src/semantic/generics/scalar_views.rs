//! Scalar `abs` type arguments (ADR-0046 2.3, ADR-0126, `E1147`).
//!
//! A scalar is a value and has no view. `Option[abs Int]` would pass the scalar
//! by value where the payload is a pointer, so it is rejected at the type, and
//! so is the instantiation of a generic declaration that holds `abs T` with a
//! scalar `T`.

use crate::ast::{EnumPayload, GenericParam, Role, StructField, StructFieldRole, TypeName};

use super::super::analyzer::Analyzer;
use super::super::errors::{ScalarViewTypeError, SemanticError, SemanticErrorKind};

impl Analyzer {
    /// Rejects every direct type argument written `abs <scalar>`.
    /// REQ-VIEW-0016: a direct `abs` scalar type argument is rejected (`E1147`).
    pub(super) fn reject_scalar_view_arguments(
        &self,
        type_name: &TypeName,
    ) -> Result<(), SemanticError> {
        for argument in &type_name.arguments {
            if argument.reference_role == Some(Role::Abs) && self.has_no_view(argument) {
                return Err(scalar_view_error(
                    ScalarViewTypeError::Argument { type_name: argument.name.clone() },
                    argument,
                ));
            }
        }
        Ok(())
    }

    /// Rejects an enum payload type written `abs <scalar>` (`V(abs Int)`).
    /// REQ-VIEW-0019, REQ-VIEW-0016: an `abs` payload of a scalar type is rejected (`E1147`).
    pub(in crate::semantic) fn reject_scalar_view_payload(
        &self,
        payload: &TypeName,
    ) -> Result<(), SemanticError> {
        if payload.reference_role == Some(Role::Abs) && self.has_no_view(payload) {
            return Err(scalar_view_error(
                ScalarViewTypeError::Argument { type_name: payload.name.clone() },
                payload,
            ));
        }
        Ok(())
    }

    /// Rejects `Name[Scalar]` when the declaration of `Name` holds `abs P` for
    /// the parameter `P` bound to that scalar.
    pub(super) fn reject_scalar_view_instantiation(
        &self,
        name: &str,
        arguments: &[TypeName],
    ) -> Result<(), SemanticError> {
        let parameters = self.declared_generic_parameters(name);
        let mut views = Vec::new();
        let declared = self.declared_field_types(name);
        for field_type in &declared {
            collect_abs_names(field_type, &mut views);
        }
        for (parameter, argument) in parameters.iter().zip(arguments) {
            if views.contains(&parameter.name.as_str()) && self.has_no_view(argument) {
                return Err(scalar_view_error(
                    ScalarViewTypeError::Instantiation {
                        declaration: name.to_owned(),
                        parameter: parameter.name.clone(),
                        type_name: argument.name.clone(),
                    },
                    argument,
                ));
            }
        }
        Ok(())
    }

    /// Whether `argument` is the type of a value, which has no view (ADR-0046 2.3, E1147).
    fn has_no_view(&self, argument: &TypeName) -> bool {
        argument.arguments.is_empty() && self.type_is_scalar(argument)
    }

    fn declared_generic_parameters(&self, name: &str) -> &[GenericParam] {
        if let Some(definition) = self.struct_types.get(name) {
            return &definition.generic_parameters;
        }
        self.enum_types.get(name).map_or(&[], |definition| &definition.generic_parameters)
    }

    /// The types of the fields or payloads of the declaration `name`; the type of a view has its
    /// role.
    fn declared_field_types(&self, name: &str) -> Vec<TypeName> {
        if let Some(definition) = self.struct_types.get(name) {
            let view = |field: &StructField| TypeName {
                reference_role: Some(Role::Abs),
                ..field.ty.clone()
            };
            let stored = |field: &StructField| match field.role {
                StructFieldRole::Abs => view(field),
                _ => field.ty.clone(),
            };
            return definition.fields.iter().map(stored).collect();
        }
        let Some(definition) = self.enum_types.get(name) else { return Vec::new() };
        let mut types = Vec::new();
        for variant in &definition.variants {
            match &variant.payload {
                EnumPayload::Unit => {}
                EnumPayload::Tuple(payload) => types.extend(payload.iter().cloned()),
                EnumPayload::Struct(fields) => {
                    types.extend(fields.iter().map(|field| field.ty.clone()));
                }
            }
        }
        types
    }
}

/// Collects the names written `abs <name>` anywhere inside `type_name`.
fn collect_abs_names<'a>(type_name: &'a TypeName, names: &mut Vec<&'a str>) {
    if type_name.reference_role == Some(Role::Abs) && type_name.arguments.is_empty() {
        names.push(&type_name.name);
    }
    for argument in &type_name.arguments {
        collect_abs_names(argument, names);
    }
}

fn scalar_view_error(error: ScalarViewTypeError, at: &TypeName) -> SemanticError {
    SemanticError { kind: SemanticErrorKind::ScalarViewType(error), span: at.span }
}
