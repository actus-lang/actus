use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Program, StructDef, TopLevelDecl, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{DeclaredPlace, SemanticError, SemanticErrorKind};

/// Rejects the second of two declarations that give one name to two types of a different kind. The
/// name of a type says what takes part in an action, and a struct, an enum and a pack are each a
/// type; a role names what a type can do, and may have the name of a type. Two types of one kind
/// have their own rules.
/// REQ-TYPE-0080
pub(in crate::semantic) fn reject_types_of_one_name(
    program: &Program,
) -> Result<(), SemanticError> {
    let mut kinds = BTreeMap::new();
    for declaration in &program.declarations {
        let (name, kind, span) = match declaration {
            TopLevelDecl::Struct(definition) => (&definition.name, "a struct", definition.span),
            TopLevelDecl::Enum(definition) => (&definition.name, "an enum", definition.span),
            TopLevelDecl::Pack(pack) => (&pack.name, "a pack", pack.span),
            _ => continue,
        };
        let first = *kinds.entry(name).or_insert(kind);
        if first != kind {
            let kind = SemanticErrorKind::TypesOfOneName(name.clone(), [first, kind]);
            return Err(SemanticError { kind, span });
        }
    }
    Ok(())
}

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
            self.declared_types.declare(definition.identity, &definition.name);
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
