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

    /// Resolves `type_name` with every type written in it, and names its array capacities by their
    /// values.
    pub(super) fn normalize_array_capacities(
        &self,
        type_name: &mut TypeName,
    ) -> Result<(), SemanticError> {
        self.resolve_type_reference(type_name)?;
        self.write_capacity_values(type_name);
        Ok(())
    }

    /// Writes the value of each array capacity in `type_name`, which is resolved, that names a
    /// constant. REQ-CG-0049: the capacity then is that value, so it takes the identity of the
    /// value with its spelling and never keeps the identity of the name it was written with.
    pub(super) fn write_capacity_values(&self, type_name: &mut TypeName) {
        if type_name.is_language_type("Array")
            && let [element, capacity] = type_name.arguments.as_mut_slice()
        {
            self.write_capacity_values(element);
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
            return;
        }
        let types = (0..type_name.arguments.len())
            .filter(|place| !self.takes_a_number(type_name, *place))
            .collect::<Vec<_>>();
        types
            .into_iter()
            .for_each(|place| self.write_capacity_values(&mut type_name.arguments[place]));
    }
}
