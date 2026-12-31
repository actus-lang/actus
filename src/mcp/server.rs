//! The request loop: reads messages, answers them in order, and keeps the
//! one piece of state the protocol needs, whether the client has initialized
//! the session.

use std::io::{self, BufRead, Write};
use std::path::Path;

use serde_json::{Value, json};

use super::lifecycle::initialize_result;
use super::protocol::{
    Incoming, METHOD_NOT_FOUND, RpcError, error_response, parse_incoming, success_response,
};
use super::tools::{Confinement, ToolContext, call_tool, tool_descriptors};
use super::transport::{read_line, write_message};
use crate::configuration::LoadPolicy;
use crate::packages::registry::DEFAULT_REGISTRY_URL;

/// Serves one MCP session: reads messages from `reader` until it ends and
/// writes every response to `writer`, one per line. `root` is the directory
/// the tools may read below; paths a client sends are relative to it.
///
/// Nothing else is written to `writer`, and the server writes to no other
/// stream and to no file. The result is an error only when a stream fails; a
/// client that closes its end ends the session normally.
#[cfg(test)]
pub(crate) fn serve(root: &Path, reader: impl BufRead, writer: impl Write) -> io::Result<()> {
    serve_with_policy(root, LoadPolicy::require_without_registry(), reader, writer)
}

/// Like [`serve`], with the policy the tools load projects under: the lockfile
/// policy and the registry context of the command line that started the
/// server.
pub(crate) fn serve_with_policy(
    root: &Path,
    policy: LoadPolicy,
    reader: impl BufRead,
    writer: impl Write,
) -> io::Result<()> {
    serve_with_catalog(root, policy, DEFAULT_REGISTRY_URL, reader, writer)
}

/// Like [`serve_with_policy`], with the registry whose catalog `package_search`
/// and `package_info` read: the default registry for the command line.
pub(crate) fn serve_with_catalog(
    root: &Path,
    policy: LoadPolicy,
    catalog_registry: &str,
    mut reader: impl BufRead,
    mut writer: impl Write,
) -> io::Result<()> {
    let context = ToolContext::new(Confinement::new(root)?, policy, catalog_registry);
    let mut server = Server { context, initialized: false };
    while let Some(line) = read_line(&mut reader)? {
        let response = match parse_incoming(&line) {
            Ok(incoming) => server.respond(incoming),
            Err(rejected) => Some(error_response(&rejected.id, &rejected.error)),
        };
        if let Some(response) = response {
            write_message(&mut writer, &response)?;
        }
    }
    Ok(())
}

struct Server {
    context: ToolContext,
    initialized: bool,
}

impl Server {
    /// The response to `incoming`, or `None` for a message that gets none.
    fn respond(&mut self, incoming: Incoming) -> Option<Value> {
        match incoming {
            Incoming::Request { id, method, params } => {
                let outcome = self.handle_request(&method, &params);
                Some(match outcome {
                    Ok(result) => success_response(&id, result),
                    Err(error) => error_response(&id, &error),
                })
            }
            Incoming::Notification | Incoming::Response => None,
        }
    }

    fn handle_request(&mut self, method: &str, params: &Value) -> Result<Value, RpcError> {
        match method {
            "initialize" => {
                let result = initialize_result(params)?;
                self.initialized = true;
                Ok(result)
            }
            "ping" => Ok(json!({})),
            _ if !self.initialized => {
                Err(RpcError::new(super::protocol::INVALID_REQUEST, "server not initialized"))
            }
            "tools/list" => Ok(json!({ "tools": tool_descriptors() })),
            "tools/call" => call_tool(&self.context, params),
            _ => Err(RpcError::new(METHOD_NOT_FOUND, format!("method not found: `{method}`"))),
        }
    }
}
