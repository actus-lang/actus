use crate::ast::{PackDecl, StructDef, TypeName};

use super::super::analyzer::Analyzer;
use crate::semantic::TypeSubstitution;

impl Analyzer {
    /// The struct that `type_name` names; `None` for a type parameter with the name of one, which
    /// has no fields.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn named_struct(&self, type_name: &TypeName) -> Option<&StructDef> {
        self.struct_types.get(&type_name.name).filter(|_| !type_name.is_type_parameter())
    }

    /// The pack that `type_name` names; `None` for a type parameter with the name of one.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn named_pack(&self, type_name: &TypeName) -> Option<&PackDecl> {
        self.pack_types.get(&type_name.name).filter(|_| !type_name.is_type_parameter())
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
            && let Some(pack) = self.named_pack(&type_name)
        {
            return Some(pack.storage.type_name().clone());
        }
        if self.named_pack(&type_name).is_some() {
            return self.pack_field(&type_name.name, field).map(|field| field.ty.clone());
        }
        let definition = self.named_struct(&type_name)?;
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
