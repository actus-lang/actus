mod arena_release;
mod escaping_views;
mod foreign_views;
mod held_views;
mod local_arenas;
mod place_replacements;
mod resources;
mod returns;
mod taken_parts;
mod temporaries;
mod validation;
mod view_field_paths;
mod view_lifetimes;
mod view_reads;

pub(crate) use held_views::{HeldViews, union};
pub(crate) use returns::returned_arms_span;
pub(in crate::semantic) use view_reads::path_prefix;
