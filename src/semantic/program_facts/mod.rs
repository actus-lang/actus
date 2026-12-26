//! The program stage of the analysis (ADR-0149). Analysing a unit records what
//! the checks of the whole program need to know about it; after every unit is
//! analysed, those checks run once over the units together.

mod drop_reentry;
mod endless_instances;
mod fixed_sizes;
mod foreign_views;
mod handed_capacities;
mod handed_views;
mod parameter_uses;
mod program;
mod recursive_paths;
mod scalar_views;
mod type_sizes;
mod unit_facts;

pub(super) use fixed_sizes::is_unsized_language_type;
pub(crate) use handed_capacities::LARGEST_CAPACITY;
pub(super) use handed_capacities::is_capacity;
pub(crate) use program::check_program;
pub(crate) use type_sizes::LARGEST_VALUE;
pub use unit_facts::UnitFacts;
pub(crate) use unit_facts::{
    Body, BodyId, Call, Callee, DropContract, ForeignViewCheck, PathContract, Release, Storage,
    TypeShape, declaration_key, identity_key,
};
