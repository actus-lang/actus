//! The arguments of a tool call, read against the tool's input schema.
//!
//! A call whose arguments do not match the schema is a protocol error
//! (`-32602`), as MCP specifies; the tool never sees it.

use serde_json::{Map, Value};

use crate::mcp::protocol::RpcError;

/// The arguments object of one call, with the property names the tool
/// declares. A property that is not declared is rejected, as the schema's
/// `additionalProperties: false` says.
pub(super) struct Arguments<'a> {
    properties: Option<&'a Map<String, Value>>,
}

impl<'a> Arguments<'a> {
    /// `value` is the `arguments` of the call: an object, or absent. Every
    /// property must be one of `declared`.
    pub(super) fn read(value: &'a Value, declared: &[&str]) -> Result<Self, RpcError> {
        let properties = match value {
            Value::Object(properties) => Some(properties),
            Value::Null => None,
            _ => return Err(RpcError::invalid_params("`arguments` must be an object")),
        };
        let unknown = properties
            .into_iter()
            .flat_map(Map::keys)
            .find(|key| !declared.contains(&key.as_str()));
        if let Some(unknown) = unknown {
            return Err(RpcError::invalid_params(format!("unknown argument `{unknown}`")));
        }
        Ok(Self { properties })
    }

    pub(super) fn required_string(&self, name: &str) -> Result<&'a str, RpcError> {
        self.optional_string(name)?
            .ok_or_else(|| RpcError::invalid_params(format!("`{name}` is required")))
    }

    pub(super) fn optional_string(&self, name: &str) -> Result<Option<&'a str>, RpcError> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(RpcError::invalid_params(format!("`{name}` must be a string"))),
        }
    }

    pub(super) fn optional_flag(&self, name: &str) -> Result<Option<bool>, RpcError> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => Err(RpcError::invalid_params(format!("`{name}` must be a boolean"))),
        }
    }

    /// A 1-based position: an integer of at least 1.
    pub(super) fn optional_position(&self, name: &str) -> Result<Option<usize>, RpcError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        value
            .as_u64()
            .filter(|position| *position >= 1)
            .and_then(|position| usize::try_from(position).ok())
            .map(Some)
            .ok_or_else(|| RpcError::invalid_params(format!("`{name}` must be an integer >= 1")))
    }

    pub(super) fn required_position(&self, name: &str) -> Result<usize, RpcError> {
        self.optional_position(name)?
            .ok_or_else(|| RpcError::invalid_params(format!("`{name}` is required")))
    }

    pub(super) fn get(&self, name: &str) -> Option<&'a Value> {
        self.properties.and_then(|properties| properties.get(name))
    }
}
