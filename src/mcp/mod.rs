//! The Model Context Protocol server behind `actus mcp` (ADR-0127).
//!
//! The server speaks MCP over a pair of byte streams, one JSON-RPC message per
//! line, and offers seven tools, six of them read-only: `check`, `explain`,
//! `binding_state` and `signature`, which read the project, and
//! `package_search` and `package_info`, which read the package catalog of a
//! registry (ADR-0144). The seventh, `package_add`, is the one that writes: it
//! adds a dependency to `Actus.toml` and `Actus.lock` as `actus add` does. The
//! server has no analysis of its own: each tool builds a request for
//! [`crate::project::check`], the diagnostic catalog or the registry and renders
//! the answer as JSON.
//!
//! The server writes only to the writer it is given and never to the process's
//! standard streams, and reads files only below the root directory it is
//! started with (the package tools read only the files of one registry). The
//! only files it writes are `Actus.toml` and `Actus.lock` of the project at
//! the root, and only through `package_add`. It depends on neither `cli` nor
//! `lsp`; the command line only supplies the streams and the root.

mod lifecycle;
mod protocol;
mod server;
mod tools;
mod transport;

#[cfg(test)]
mod tests;

pub(crate) use server::serve_with_policy;
#[cfg(test)]
pub(crate) use server::{serve, serve_with_catalog};
