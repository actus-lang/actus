//! Reading a registry that serves static files (ADR-0139 rule R1).
//!
//! A registry is a base URL. `config.json` at the base names where archives
//! are downloaded from, and `index/<owner>/<name>` lists the versions of one
//! package. [`RegistryReader`] reads both through a [`RegistryTransport`]:
//! `file://` reads files, `https://` is the only transport that touches the
//! network.

mod config;
mod error;
mod https;
mod index_entry;
mod reader;
mod transport;

pub use config::RegistryConfig;
pub use error::IndexError;
pub use https::HttpsTransport;
pub use index_entry::{IndexDependency, IndexEntry};
pub use reader::RegistryReader;
pub use transport::{FetchError, FileTransport, RegistryTransport};

#[cfg(test)]
mod tests;
