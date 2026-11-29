//! JSON-RPC 2.0 messages: what the server accepts and the shape of what it
//! answers.

use serde_json::{Value, json};

/// The error codes of JSON-RPC 2.0 that the server uses.
pub(super) const PARSE_ERROR: i64 = -32700;
pub(super) const INVALID_REQUEST: i64 = -32600;
pub(super) const METHOD_NOT_FOUND: i64 = -32601;
pub(super) const INVALID_PARAMS: i64 = -32602;

/// A failure answered as a JSON-RPC error object.
#[derive(Debug)]
pub(super) struct RpcError {
    pub(super) code: i64,
    pub(super) message: String,
}

impl RpcError {
    pub(super) fn new(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    pub(super) fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(INVALID_PARAMS, message)
    }
}

/// One message from the client that the server acts on.
#[derive(Debug)]
pub(super) enum Incoming {
    /// A call with an `id`: it gets exactly one response.
    Request { id: Value, method: String, params: Value },
    /// A call without an `id`: it gets none.
    Notification,
    /// A response to a call of the server. The server makes no calls, so it
    /// has nothing to do with one.
    Response,
}

/// A message that is not a valid request, with the id to answer under:
/// `null` when the message did not carry a usable one.
#[derive(Debug)]
pub(super) struct Rejected {
    pub(super) id: Value,
    pub(super) error: RpcError,
}

/// Reads one JSON-RPC message from the bytes of a line.
pub(super) fn parse_incoming(line: &[u8]) -> Result<Incoming, Rejected> {
    let message: Value = serde_json::from_slice(line).map_err(|error| Rejected {
        id: Value::Null,
        error: RpcError::new(PARSE_ERROR, format!("parse error: {error}")),
    })?;
    let Value::Object(mut object) = message else {
        return Err(invalid_request(Value::Null, "a message must be one JSON object"));
    };
    let id = match object.remove("id") {
        None => None,
        Some(id @ (Value::String(_) | Value::Number(_))) => Some(id),
        Some(_) => return Err(invalid_request(Value::Null, "`id` must be a string or a number")),
    };
    let echoed = id.clone().unwrap_or(Value::Null);
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err(invalid_request(echoed, "`jsonrpc` must be \"2.0\""));
    }
    let method = match object.remove("method") {
        Some(Value::String(method)) => method,
        None if object.contains_key("result") || object.contains_key("error") => {
            return Ok(Incoming::Response);
        }
        _ => return Err(invalid_request(echoed, "`method` must be a string")),
    };
    let params = object.remove("params").unwrap_or(Value::Null);
    Ok(match id {
        Some(id) => Incoming::Request { id, method, params },
        None => Incoming::Notification,
    })
}

fn invalid_request(id: Value, message: &str) -> Rejected {
    Rejected { id, error: RpcError::new(INVALID_REQUEST, message) }
}

/// The response that carries `result` for the request `id`.
pub(super) fn success_response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The response that carries `error` for the request `id`.
pub(super) fn error_response(id: &Value, error: &RpcError) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": error.code, "message": error.message },
    })
}
