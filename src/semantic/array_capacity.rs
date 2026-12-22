use crate::ast::TypeName;

use super::analyzer::Analyzer;
use super::errors::SemanticError;

impl Analyzer {
    /// REQ-TYPE-0038: records that the program holds values of `type_name`.
    pub(super) fn record_held_type(&mut self, type_name: &TypeName) -> Result<(), SemanticError> {
        let mut held = type_name.clone();
        self.normalize_array_capacities(&mut held)?;
        let held = (self.current_generic_owner.clone(), held);
        if self.known_held_types.insert(held.clone()) {
            self.held_types.push(held);
        }
        Ok(())
    }

    /// Writes the value of each array capacity in `type_name` that names a constant. REQ-CG-0049:
    /// the capacity then is that value, so it takes the identity of the value with its spelling
    /// and never keeps the identity of the name it was written with.
    pub(super) fn normalize_array_capacities(
        &self,
        type_name: &mut TypeName,
    ) -> Result<(), SemanticError> {
        self.resolve_type_reference(type_name)?;
        if type_name.name == "Array" && type_name.arguments.len() == 2 {
            self.normalize_array_capacities(&mut type_name.arguments[0])?;
            let capacity = &mut type_name.arguments[1];
            if capacity.name.parse::<u32>().is_err()
                && !self.is_const_generic_parameter(&capacity.name)
                && let Some(value) = super::packs::evaluate_constant_name(
                    &capacity.name,
                    &self.constant_initializers,
                    &mut Vec::new(),
                )
            {
                capacity.name = value.to_string();
                capacity.resolved =
                    TypeName::constant(&capacity.name, &capacity.name, capacity.span).resolved;
            }
            return Ok(());
        }
        for argument in &mut type_name.arguments {
            if argument.name.parse::<u32>().is_ok()
                || self.is_const_generic_parameter(&argument.name)
                || self.constants.contains_key(&argument.name)
            {
                continue;
            }
            self.normalize_array_capacities(argument)?;
        }
        Ok(())
    }
}
