use crate::ast::{Expr, TypeName};

use super::super::analyzer::Analyzer;
use crate::semantic::TypeSubstitution;

impl Analyzer {
    pub(crate) fn expression_struct_type(&self, expression: &Expr) -> Option<String> {
        self.resolved_type_name(expression).and_then(|type_name| {
            self.struct_types
                .contains_key(&type_name.name)
                .then(|| super::access::canonical_type_name(&type_name))
        })
    }

    pub(crate) fn expression_pack_type(&self, expression: &Expr) -> Option<String> {
        self.resolved_type_name(expression).and_then(|type_name| {
            self.pack_types
                .contains_key(&type_name.name)
                .then(|| super::access::canonical_type_name(&type_name))
        })
    }

    pub(super) fn inferred_call_type(&self, expression: &Expr) -> Option<TypeName> {
        let Expr::Call { span, .. } = expression else {
            return None;
        };
        self.inferred_expression_types.get(&self.expression_cache_key(*span)).cloned()
    }

    pub(super) fn identifier_type_name(
        &self,
        name: &str,
        span: crate::lexer::SourceSpan,
    ) -> Option<TypeName> {
        if self.is_const_generic_parameter(name) {
            return Some(TypeName::builtin("Usize", Vec::new(), None, span));
        }
        let index = self.binding(name, span).ok()?;
        self.binding_type_names
            .get(&index)
            .cloned()
            .or_else(|| self.binding_enum_type_applications.get(&index).cloned())
            .or_else(|| self.binding_struct_type_applications.get(&index).cloned())
            .or_else(|| self.binding_struct_type_names.get(&index).cloned())
            .or_else(|| self.binding_struct_types.get(&index).cloned())
    }

    /// The type of the field `field` of a value of `type_name`; a box has the
    /// fields of its contents (REQ-STD-0020).
    pub(crate) fn specialized_field_type(
        &self,
        type_name: &TypeName,
        field: &str,
    ) -> Option<TypeName> {
        let type_name = self.contents_type(type_name.clone());
        if field == "storage"
            && let Some(pack) = self.pack_types.get(&type_name.name)
        {
            return Some(pack.storage.type_name().clone());
        }
        if let Some(pack_field) = self.pack_field(&type_name.name, field) {
            return Some(pack_field.ty.clone());
        }
        let definition = self.struct_types.get(&type_name.name)?;
        let field = definition.fields.iter().find(|candidate| candidate.name == field)?;
        if type_name.arguments.is_empty() {
            let mut field_type = field.ty.clone();
            self.normalize_array_capacities(&mut field_type).ok()?;
            return Some(field_type.clone());
        }
        TypeSubstitution::for_type(
            &definition.name,
            &definition.generic_parameters,
            &type_name.arguments,
            type_name.span,
        )
        .ok()
        .and_then(|substitution| {
            let mut field_type = substitution.apply(&field.ty);
            self.normalize_array_capacities(&mut field_type).ok()?;
            Some(field_type.clone())
        })
    }
}
