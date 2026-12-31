//! Packages: their identity, public interface, archive, checksum form and
//! registry (ADR-0139).

pub mod archive;
pub(crate) mod identity;
pub mod integrity;
pub mod interface;
pub mod registry;
