mod arrays;
mod compound;
mod fields;
mod metadata;
mod structs;
mod values;

pub(super) use structs::{lower_slot, observed_parts};
pub(super) use values::{
    assign_struct_literal, lower_aggregate_expression, lower_array_element,
    lower_array_element_assignment, lower_array_element_location, lower_field_assignment,
    lower_field_compound_assignment, parameter_nominal_types,
};
