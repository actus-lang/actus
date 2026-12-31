//! REQ-TYPE-0083: an array holds from 1 to [`LARGEST_CAPACITY`] elements. The capacity of an array
//! can come from a const parameter, and a type or a call that gives the parameter can be in any
//! unit.

use crate::ast::TypeName;
use crate::semantic::errors::{HandedCapacity, SemanticError, SemanticErrorKind};

use super::parameter_uses::ParameterUses;
use super::program::{Maker, ProgramFacts};
use super::unit_facts::declaration_key;

/// The most elements that an array holds: the count of its elements is an `u32` in every layout.
pub(crate) const LARGEST_CAPACITY: u32 = u32::MAX;

impl ProgramFacts<'_> {
    /// Rejects, with `E1083`, a type of the program that gives an array a capacity that no array
    /// has: where the type is declared or written, or, for one that a generic verb makes of its
    /// parameters, at the call that gives them. The place that gives a parameter the number comes
    /// before the ones that only have the array through it.
    /// REQ-TYPE-0083
    pub(super) fn reject_handed_capacities(&self) -> Result<(), SemanticError> {
        let capacities = self.parameter_uses(&array_capacity);
        let mut unnamed = None;
        self.check_types(&mut |type_name, span, maker| match self.capacity_fault_in(
            type_name,
            maker,
            &capacities,
        ) {
            Some(kind @ SemanticErrorKind::HandedCapacity(_)) => Err(SemanticError { kind, span }),
            Some(kind) => {
                unnamed.get_or_insert(SemanticError { kind, span });
                Ok(())
            }
            None => Ok(()),
        })?;
        unnamed.map_or(Ok(()), Err)
    }

    /// What is wrong when an array in `type_name` has a capacity that no array has. The const parameter that
    /// gives it is one of the verb `maker` that makes the type, or one of a declaration that the
    /// type names. The array that a foreign verb hands back names none.
    fn capacity_fault_in(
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
            if !is_capacity || !is_no_capacity(argument) {
                return self.capacity_fault_in(argument, maker, capacities);
            }
            let (giver, parameter) = match maker {
                Some(maker) if !is_no_capacity(maker.written) => {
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
            let number = argument.name.clone();
            let fault = HandedCapacity { giver, parameter, number };
            Some(SemanticErrorKind::HandedCapacity(Box::new(fault)))
        })
    }
}

fn array_capacity(type_name: &TypeName) -> Option<&TypeName> {
    type_name.is_language_type("Array").then(|| &type_name.arguments[1])
}

/// Whether `argument` is a number that no array has as its capacity.
fn is_no_capacity(argument: &TypeName) -> bool {
    argument.name.parse::<u64>().is_ok_and(|number| !is_capacity(number))
}

/// REQ-TYPE-0083: whether an array can hold `number` elements.
pub(in crate::semantic) fn is_capacity(number: u64) -> bool {
    (1..=u64::from(LARGEST_CAPACITY)).contains(&number)
}
