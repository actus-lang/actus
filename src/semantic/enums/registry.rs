use std::collections::{BTreeMap, HashSet};

use crate::ast::{
    DeclarationId, EnumDef, EnumPayload, Program, StructDef, TopLevelDecl, TypeName,
    builtin_enum_definitions,
};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// Collects every enum name first, so payload types declared later in the
    /// unit (structs, packs, other enums) can still be found. Payloads are
    /// validated afterwards by `validate_enum_declarations`.
    pub(in crate::semantic) fn register_enums(
        &mut self,
        program: &Program,
    ) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Enum(definition) = declaration else { continue };
            // A conflicting second declaration of one enum name never reaches
            // this point: the parser rejects it in one file (E0005) and the
            // module plan rejects it across files and modules (E1106, E1110).
            // An identical repeat is allowed; the first declaration stays.
            let existing = self.enum_types.get(&definition.name);
            debug_assert!(
                existing.is_none_or(|existing| existing == definition),
                "enum `{}` is declared twice with different definitions; E0005, E1106 or E1110 must reject this earlier",
                definition.name
            );
            self.enum_types.entry(definition.name.clone()).or_insert_with(|| definition.clone());
        }
        for definition in builtin_enum_definitions() {
            self.enum_types.entry(definition.name.clone()).or_insert(definition);
        }
        Ok(())
    }

    /// Validates the payload types of every registered enum. It runs after
    /// structs and packs are registered, so a payload may name any of them.
    pub(in crate::semantic) fn validate_enum_declarations(&mut self) -> Result<(), SemanticError> {
        let definitions = self.enum_types.values().cloned().collect::<Vec<_>>();
        for definition in definitions {
            self.validate_enum_definition(&definition)?;
        }
        Ok(())
    }

    fn validate_enum_definition(&mut self, definition: &EnumDef) -> Result<(), SemanticError> {
        if definition.variants.is_empty() {
            return Err(SemanticError {
                kind: SemanticErrorKind::EmptyEnum { name: definition.name.clone() },
                span: definition.span,
            });
        }
        let previous_owner = self.current_generic_owner.take();
        self.current_generic_owner =
            (!definition.generic_parameters.is_empty()).then(|| definition.name.clone());
        let result = self.with_generic_scope(&definition.generic_parameters, |analyzer| {
            for variant in &definition.variants {
                let types = match &variant.payload {
                    EnumPayload::Unit => Vec::new(),
                    EnumPayload::Tuple(types) => types.iter().collect(),
                    EnumPayload::Struct(fields) => fields.iter().map(|field| &field.ty).collect(),
                };
                for type_name in types {
                    analyzer.reject_scalar_view_payload(type_name)?;
                    analyzer.validate_type_reference(type_name)?;
                }
            }
            Ok(())
        });
        self.current_generic_owner = previous_owner;
        result
    }

    /// REQ-TYPE-0003, REQ-OWN-0028: a recursive definition without indirection is rejected.
    /// The types are walked in the order of their names and the message names the type at
    /// which the cycle closes, so one program always reports the same type (BUG-0232).
    pub(in crate::semantic) fn validate_recursive_types(&self) -> Result<(), SemanticError> {
        let graph = self.type_dependency_graph();
        let mut visited = HashSet::new();
        for name in graph.keys() {
            if let Some(cycle) = find_cycle(name, &graph, &mut Vec::new(), &mut visited) {
                return Err(SemanticError {
                    span: self.type_span(&cycle),
                    kind: SemanticErrorKind::RecursiveType { name: cycle },
                });
            }
        }
        Ok(())
    }

    fn type_dependency_graph(&self) -> BTreeMap<String, Vec<String>> {
        let mut graph = BTreeMap::new();
        for (name, definition) in &self.struct_types {
            graph.insert(name.clone(), struct_dependencies(definition, self));
        }
        for (name, definition) in &self.enum_types {
            graph.insert(name.clone(), enum_dependencies(definition, self));
        }
        graph
    }

    fn type_span(&self, name: &str) -> SourceSpan {
        self.struct_types
            .get(name)
            .map(|definition| definition.span)
            .or_else(|| self.enum_types.get(name).map(|definition| definition.span))
            .unwrap_or(SourceSpan::new(0, 0))
    }

    /// REQ-TYPE-0003, BUG-0232: the key of the struct or enum that `type_name` names, compared
    /// by canonical identity (ADR-0108, ADR-0141). A type parameter names no declaration, so a
    /// parameter spelled like a program type, such as the `T` and `E` of `Result[T, E]`, is
    /// never taken for that type, and a type of another module is found by its declared key.
    pub(in crate::semantic) fn declaration_named_by(&self, type_name: &TypeName) -> Option<String> {
        let declared = match type_name.resolved {
            Some(_) => {
                let head = TypeName { arguments: Vec::new(), ..type_name.clone() };
                self.normalize_imported_type_name(&head).name
            }
            None => type_name.name.clone(),
        };
        let names = |identity: Option<DeclarationId>| match (identity, type_name.resolved) {
            (Some(declaration), Some(named)) => declaration == named,
            _ => true,
        };
        let structure = self.struct_types.get(&declared).is_some_and(|found| names(found.identity));
        let enumeration = self.enum_types.get(&declared).is_some_and(|found| names(found.identity));
        (structure || enumeration).then_some(declared)
    }
}

fn struct_dependencies(definition: &StructDef, analyzer: &Analyzer) -> Vec<String> {
    definition.fields.iter().filter_map(|field| analyzer.declaration_named_by(&field.ty)).collect()
}

fn enum_dependencies(definition: &EnumDef, analyzer: &Analyzer) -> Vec<String> {
    definition
        .variants
        .iter()
        .flat_map(|variant| match &variant.payload {
            EnumPayload::Unit => Vec::new(),
            EnumPayload::Tuple(types) => types
                .iter()
                .filter_map(|type_name| analyzer.declaration_named_by(type_name))
                .collect(),
            EnumPayload::Struct(fields) => {
                fields.iter().filter_map(|field| analyzer.declaration_named_by(&field.ty)).collect()
            }
        })
        .collect()
}

fn find_cycle(
    name: &str,
    graph: &BTreeMap<String, Vec<String>>,
    path: &mut Vec<String>,
    visited: &mut HashSet<String>,
) -> Option<String> {
    if let Some(position) = path.iter().position(|candidate| candidate == name) {
        return path.get(position).cloned();
    }
    if !visited.insert(name.to_owned()) {
        return None;
    }
    path.push(name.to_owned());
    for dependency in graph.get(name).into_iter().flatten() {
        if let Some(cycle) = find_cycle(dependency, graph, path, visited) {
            return Some(cycle);
        }
    }
    path.pop();
    None
}
