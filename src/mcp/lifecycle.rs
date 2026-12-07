//! The `initialize` exchange: protocol version negotiation and the
//! description of this server.

use serde_json::{Value, json};

use super::protocol::RpcError;

/// The protocol versions the server speaks, newest first.
const SUPPORTED_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// What an agent needs to know before it calls a tool.
const INSTRUCTIONS: &str = "Actus compiler tools. All tools are read-only: they never write a file and never run a program. Paths are relative to the server root (the directory of `--root`, or the directory the server was started in) and must stay inside it. Use `check` for the diagnostics of a project (apply only fixes whose applicability is `safe` without asking), `explain` for the catalog entry of an E#### code, `binding_state` for the type and ownership state of the bindings at a line (the state at that place, not at the end of the verb), and `signature` for the parameters, roles, return type and documentation of a verb.";

/// The version the server speaks with a client that asks for
/// `requested`: the same one when it is supported, else the newest.
fn negotiated_version(requested: &str) -> &'static str {
    SUPPORTED_VERSIONS
        .iter()
        .find(|version| **version == requested)
        .copied()
        .unwrap_or(SUPPORTED_VERSIONS[0])
}

/// The result of `initialize` for the client's `params`.
pub(super) fn initialize_result(params: &Value) -> Result<Value, RpcError> {
    let requested = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("`protocolVersion` must be a string"))?;
    Ok(json!({
        "protocolVersion": negotiated_version(requested),
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "actus",
            "title": "Actus compiler",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "instructions": format!(
            "{INSTRUCTIONS} Edition: {}.",
            crate::configuration::DEFAULT_EDITION
        ),
    }))
}
