use crate::ast::{EnumDef, TypeName};

use crate::semantic::analyzer::Analyzer;

impl Analyzer {
    /// The enum that `type_name` names; `None` for a type parameter with the name of one, which
    /// has no variants.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn named_enum(&self, type_name: &TypeName) -> Option<&EnumDef> {
        self.enum_types.get(&type_name.name).filter(|_| !type_name.is_type_parameter())
    }
}
