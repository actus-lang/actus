use crate::ast::{EnumDef, EnumPayload, Program, TopLevelDecl, builtin_enum_definitions};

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
            self.declared_types.declare(definition.identity, &definition.name);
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
        let mut definitions = self.enum_types.values().cloned().collect::<Vec<_>>();
        definitions.sort_by_key(|definition| definition.span.start);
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
}
