//! The package catalog of a registry: `search.json` (ADR-0144 rule S3) and the
//! search over it (rule S4).
//!
//! The catalog is a convenience beside the index, which stays the source of
//! truth: nothing that resolves or builds reads it. [`read_catalog`] fetches
//! and checks the file through the transport of the registry's scheme;
//! [`Catalog`] answers a search and a lookup by name.

mod catalog_file;
mod error;
mod read;
mod search;

pub use catalog_file::{Catalog, CatalogEntry};
pub use error::CatalogError;
pub use read::read_catalog;

#[cfg(test)]
mod tests;
