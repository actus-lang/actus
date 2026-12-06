//! The Model Context Protocol server behind `actus mcp` (ADR-0127).
//!
//! The server speaks MCP over a pair of byte streams, one JSON-RPC message per
//! line, and offers four read-only tools: `check`, `explain`, `binding_state`
//! and `signature`. It has no analysis of its own: each tool builds a request
//! for [`crate::project_check`] or the diagnostic catalog and renders the
//! answer as JSON.
//!
//! The server writes only to the writer it is given and never to the process's
//! standard streams, reads files only below the root directory it is started
//! with, and writes no file. It depends on neither `cli` nor `lsp`; the
//! command line only supplies the streams and the root.

mod lifecycle;
mod protocol;
mod server;
mod tools;
mod transport;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use server::serve;
pub(crate) use server::serve_with_policy;
