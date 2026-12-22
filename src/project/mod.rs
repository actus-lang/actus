//! What is done to a whole project behind the front ends: its check, its
//! fixes, its publication and the metadata of its build artifacts.

pub mod artifact_metadata;
pub(crate) mod check;
pub(crate) mod fix;
pub mod publication;
