//! `tools/call`: finds the tool by name and runs it.

use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::Value;

use crate::mcp::protocol::RpcError;

use super::confinement::Confinement;
use super::outcome::ToolOutcome;
use super::{binding_state, check, explain, signature};

/// The `result` of a `tools/call` request with `params`. An unknown tool and
/// arguments that do not match the tool's schema are protocol errors; every
/// other failure is a result with `isError` set.
pub(in crate::mcp) fn call_tool(
    confinement: &Confinement,
    params: &Value,
) -> Result<Value, RpcError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("`name` must be the name of a tool"))?;
    let arguments = params.get("arguments").unwrap_or(&Value::Null);
    let handler = match name {
        check::NAME => check::call,
        explain::NAME => explain::call,
        binding_state::NAME => binding_state::call,
        signature::NAME => signature::call,
        _ => return Err(RpcError::invalid_params(format!("unknown tool `{name}`"))),
    };
    // An analysis that stops unexpectedly must not end the session.
    let outcome = catch_unwind(AssertUnwindSafe(|| handler(confinement, arguments)))
        .unwrap_or_else(|_| {
            Ok(ToolOutcome::failure("internal error: the compiler stopped while running the tool"))
        })?;
    Ok(outcome.into_result())
}
