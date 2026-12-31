mod arena_paths;
mod arena_release;
mod local_arenas;
mod loop_arenas;
mod place_replacements;
mod resources;
mod returns;
mod taken_parts;
mod temporaries;
mod validation;
mod whole_owners;

pub(in crate::semantic) use arena_paths::ArenaBranches;
pub(crate) use arena_paths::{ArenaParts, PlacedValue};
pub(crate) use arena_release::EndedArenas;
pub(crate) use local_arenas::LocalArena;
pub(crate) use loop_arenas::LoopArenas;
pub(super) use resources::enum_payload_types;
pub(crate) use returns::returned_arms;
