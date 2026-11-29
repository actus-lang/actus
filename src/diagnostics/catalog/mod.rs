//! The diagnostic catalog embedded in the compiler (ADR-0123): one Markdown
//! entry per code, read from `docs/language/diagnostics/` when the compiler is
//! built, so `actus explain` works offline and matches the compiler it ships
//! with.

mod explanations;
mod lookup;

#[cfg(test)]
mod tests;

pub use explanations::{CatalogEntry, catalog_entries, catalog_entry};
pub use lookup::{CatalogLookupError, find_catalog_entry};
