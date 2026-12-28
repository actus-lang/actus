//! The program stage of the analysis (ADR-0149). Analysing a unit records what
//! the checks of the whole program need to know about it; after every unit is
//! analysed, those checks run once over the units together.

mod budget;
mod drop_reentry;
mod endless_instances;
mod fixed_sizes;
mod foreign_views;
mod handed_capacities;
mod handed_views;
mod parameter_uses;
mod program;
mod recursive_paths;
mod release_contracts;
mod scalar_views;
mod stack_claims;
mod type_sizes;
mod unit_facts;

pub(crate) use budget::{Cost, CostPlan};
pub(super) use fixed_sizes::is_unsized_language_type;
pub(crate) use handed_capacities::LARGEST_CAPACITY;
pub(super) use handed_capacities::is_capacity;
pub(crate) use program::check_program;
pub(crate) use stack_claims::check_stack_claims;
pub(crate) use type_sizes::LARGEST_VALUE;
pub use unit_facts::UnitFacts;
pub(crate) use unit_facts::{
    Body, BodyContracts, Call, DropContract, ForeignViewCheck, PathContract, Release, ReleaseEnd,
    Storage, TypeShape, UnclaimedVerb, identity_key,
};
