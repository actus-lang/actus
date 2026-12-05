//! The `explain` tool: the catalog entry of a diagnostic code.

use serde_json::{Value, json};

use crate::diagnostics::find_catalog_entry;
use crate::mcp::protocol::RpcError;

use super::arguments::Arguments;
use super::outcome::ToolOutcome;
use super::schema::{object, tool_description};
use super::tool_context::ToolContext;

pub(super) const NAME: &str = "explain";

const DESCRIPTION: &str = "Explain a diagnostic code such as E1005: what it means, a program that triggers it and the fix. The entries are part of this compiler, so they match the diagnostics `check` reports. An unknown, retired or malformed code is an error result with the same message as `actus explain`.";

pub(super) fn descriptor() -> Value {
    tool_description(
        NAME,
        "Explain a diagnostic code",
        DESCRIPTION,
        object(
            &json!({ "code": {
                "type": "string",
                "description": "A diagnostic code: `E` and four digits, as in `E1140`.",
            } }),
            &["code"],
        ),
        object(
            &json!({
                "code": { "type": "string" },
                "title": { "type": "string" },
                "markdown": { "type": "string", "description": "The entry text, unchanged." },
            }),
            &["code", "title", "markdown"],
        ),
    )
}

pub(super) fn call(_: &ToolContext, arguments: &Value) -> Result<ToolOutcome, RpcError> {
    let arguments = Arguments::read(arguments, &["code"])?;
    let code = arguments.required_string("code")?;
    Ok(match find_catalog_entry(code) {
        Ok(entry) => ToolOutcome::answer(json!({
            "code": entry.code(),
            "title": entry.title(),
            "markdown": entry.markdown(),
        })),
        Err(error) => ToolOutcome::failure(error.to_string()),
    })
}
