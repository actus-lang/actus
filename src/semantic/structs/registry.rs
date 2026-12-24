use std::collections::BTreeSet;

use crate::ast::{Program, StructDef, TopLevelDecl, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{DeclaredPlace, SemanticError, SemanticErrorKind};

impl Analyzer {
    pub(crate) fn register_structs(&mut self, program: &Program) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Struct(definition) = declaration else { continue };
            if let Some(existing) = self.struct_types.get(&definition.name) {
                if same_struct_definition(existing, definition) {
                    continue;
                }
                return Err(SemanticError {
                    kind: SemanticErrorKind::DuplicateStructName { name: definition.name.clone() },
                    span: definition.span,
                });
            }
            self.struct_types.insert(definition.name.clone(), definition.clone());
        }
        let mut definitions = self.struct_types.values().cloned().collect::<Vec<_>>();
        definitions.sort_by_key(|definition| definition.span.start);
        for definition in definitions {
            self.validate_struct_definition(&definition)?;
        }
        Ok(())
    }

    fn validate_struct_definition(&mut self, definition: &StructDef) -> Result<(), SemanticError> {
        let previous_owner = self.current_generic_owner.take();
        self.current_generic_owner =
            (!definition.generic_parameters.is_empty()).then(|| definition.name.clone());
        let result = self.with_generic_scope(&definition.generic_parameters, |analyzer| {
            let mut field_names = BTreeSet::new();
            for field in &definition.fields {
                if !field_names.insert(field.name.clone()) {
                    return Err(SemanticError {
                        kind: SemanticErrorKind::DuplicateStructField {
                            struct_name: definition.name.clone(),
                            field: field.name.clone(),
                        },
                        span: field.span,
                    });
                }
                analyzer.validate_field_role(&definition.name, field)?;
                super::arena_holders::validate_arena_field_role(definition, field)?;
                // A field of a `repr(C)` struct has a rule of its own that names it (`E1134`).
                if definition.repr().is_none() {
                    analyzer.reject_void_declaration(&field.ty, || DeclaredPlace::Field {
                        structure: definition.name.clone(),
                        field: field.name.clone(),
                    })?;
                }
                analyzer.validate_type_reference(&field.ty)?;
            }
            Ok(())
        });
        self.current_generic_owner = previous_owner;
        result
    }

    pub(crate) fn record_struct_binding(
        &mut self,
        name: &str,
        type_name: &TypeName,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !self.struct_types.contains_key(&type_name.name) {
            return Ok(());
        }
        let index = self.binding(name, span)?;
        self.binding_struct_types.insert(index, type_name.clone());
        self.binding_struct_type_names.insert(index, type_name.clone());
        if !type_name.arguments.is_empty() {
            self.binding_struct_type_applications.insert(index, type_name.clone());
        }
        Ok(())
    }

    pub(crate) fn record_initializer_struct_type(
        &mut self,
        name: &str,
        initializer: &crate::ast::Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(type_name) = self.resolved_type_name(initializer) else { return Ok(()) };
        if !self.struct_types.contains_key(&type_name.name) {
            return Ok(());
        }
        let index = self.binding(name, span)?;
        self.binding_struct_types.insert(index, type_name.clone());
        self.binding_struct_type_names.insert(index, type_name.clone());
        if !type_name.arguments.is_empty() {
            self.binding_struct_type_applications.insert(index, type_name);
        }
        Ok(())
    }

    pub(crate) fn record_initializer_pack_type(
        &mut self,
        name: &str,
        initializer: &crate::ast::Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(type_name) = self.resolved_type_name(initializer) else { return Ok(()) };
        if !self.pack_types.contains_key(&type_name.name) {
            return Ok(());
        }
        let index = self.binding(name, span)?;
        self.binding_type_names.insert(index, type_name);
        Ok(())
    }
}

fn same_struct_definition(left: &StructDef, right: &StructDef) -> bool {
    left.is_open == right.is_open
        && left.doc == right.doc
        && left.name == right.name
        && left.generic_parameters == right.generic_parameters
        && left.metadata == right.metadata
        && left.fields.len() == right.fields.len()
        && left.fields.iter().zip(&right.fields).all(|(left, right)| {
            left.doc == right.doc
                && left.role == right.role
                && left.name == right.name
                && same_type_name(&left.ty, &right.ty)
        })
}

fn same_type_name(left: &TypeName, right: &TypeName) -> bool {
    left.name == right.name
        && left.reference_role == right.reference_role
        && left.arguments.len() == right.arguments.len()
        && left
            .arguments
            .iter()
            .zip(&right.arguments)
            .all(|(left, right)| same_type_name(left, right))
}
