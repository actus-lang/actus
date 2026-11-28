//! The diagnostic catalog embedded in the compiler (ADR-0123): one Markdown
//! entry per code, read from `docs/language/diagnostics/` when the compiler is
//! built, so `actus explain` works offline and matches the compiler it ships
//! with.

mod entry;

#[cfg(test)]
mod tests;

pub use entry::{CatalogEntry, catalog_entries, catalog_entry};
