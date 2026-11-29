//! The unsaved files of a call: the `files` argument.

use serde_json::Value;

use super::arguments::Arguments;
use crate::mcp::protocol::RpcError;

/// The text of one file as the client has it, which replaces the file on
/// disk for this call.
#[derive(Debug)]
pub(super) struct FileText {
    pub(super) path: String,
    pub(super) text: String,
}

/// Reads `files`: an array of `{path, text}` objects, or nothing.
pub(super) fn read_files(arguments: &Arguments<'_>) -> Result<Vec<FileText>, RpcError> {
    let Some(files) = arguments.get("files") else { return Ok(Vec::new()) };
    let Value::Array(entries) = files else {
        return Err(RpcError::invalid_params("`files` must be an array"));
    };
    entries.iter().map(read_file).collect()
}

fn read_file(entry: &Value) -> Result<FileText, RpcError> {
    let invalid = || RpcError::invalid_params("each `files` entry must be {path, text} strings");
    let object = entry.as_object().ok_or_else(invalid)?;
    if object.keys().any(|key| key != "path" && key != "text") {
        return Err(invalid());
    }
    let string_of = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_owned);
    Ok(FileText {
        path: string_of("path").ok_or_else(invalid)?,
        text: string_of("text").ok_or_else(invalid)?,
    })
}
