//! REQ-TYPE-0083: an array holds an element or more. The capacity of an array can come from a
//! const parameter, and a type or a call that gives the parameter can be in any unit.

use crate::ast::TypeName;
use crate::semantic::errors::{EmptyArray, SemanticError, SemanticErrorKind};

use super::parameter_uses::ParameterUses;
use super::program::{Maker, ProgramFacts};
use super::unit_facts::declaration_key;

impl ProgramFacts<'_> {
    /// Rejects, with `E1083`, a type of the program that gives an array the capacity 0: where the
    /// type is declared or written, or, for one that a generic verb makes of its parameters, at
    /// the call that gives them. The place that gives a parameter 0 comes before the ones that only
    /// have the array through it.
    /// REQ-TYPE-0083
    pub(super) fn reject_empty_arrays(&self) -> Result<(), SemanticError> {
        let capacities = self.parameter_uses(&array_capacity);
        let mut unnamed = None;
        self.check_types(&mut |type_name, span, maker| match self.empty_array_in(
            type_name,
            maker,
            &capacities,
        ) {
            Some(kind @ SemanticErrorKind::EmptyArray(_)) => Err(SemanticError { kind, span }),
            Some(kind) => {
                unnamed.get_or_insert(SemanticError { kind, span });
                Ok(())
            }
            None => Ok(()),
        })?;
        unnamed.map_or(Ok(()), Err)
    }

    /// What is wrong when an array in `type_name` has the capacity 0. The const parameter that
    /// gives it is one of the verb `maker` that makes the type, or one of a declaration that the
    /// type names. The array that a foreign verb hands back names none.
    fn empty_array_in(
        &self,
        type_name: &TypeName,
        maker: Option<Maker<'_>>,
        capacities: &ParameterUses<'_>,
    ) -> Option<SemanticErrorKind> {
        let handed_on = capacities.get(declaration_key(type_name).as_str());
        type_name.arguments.iter().enumerate().find_map(|(place, argument)| {
            let maker = maker.and_then(|maker| maker.argument(place));
            let is_declared = handed_on.is_some_and(|places| places.contains(&place));
            let is_capacity = is_declared || (place == 1 && array_capacity(type_name).is_some());
            if !is_capacity || !is_zero(argument) {
                return self.empty_array_in(argument, maker, capacities);
            }
            let (giver, capacity) = match maker {
                Some(maker) if !is_zero(maker.written) => {
                    (maker.writer.to_owned(), maker.written.name.clone())
                }
                _ if is_declared => {
                    (format!("`{}`", type_name.name), self.parameter_name(type_name, place))
                }
                _ => {
                    let capacity = argument.name.clone();
                    return Some(SemanticErrorKind::InvalidArrayCapacity { capacity });
                }
            };
            Some(SemanticErrorKind::EmptyArray(Box::new(EmptyArray { giver, capacity })))
        })
    }
}

fn array_capacity(type_name: &TypeName) -> Option<&TypeName> {
    type_name.is_language_type("Array").then(|| &type_name.arguments[1])
}

fn is_zero(argument: &TypeName) -> bool {
    argument.name.parse() == Ok(0u64)
}
