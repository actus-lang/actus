//! What a tool hands back, and how it is put in a `tools/call` result.

use serde_json::{Value, json};

use crate::project::check::CheckOutcome;

/// The outcome of a tool that ran: an answer, or a failure the agent can
/// read and act on (a bad path, an unknown code, a project that does not
/// check). Failures of the protocol are [`RpcError`](crate::mcp::protocol::RpcError)s instead.
#[derive(Debug)]
pub(super) struct ToolOutcome {
    text: String,
    structured: Option<Value>,
    is_error: bool,
}

impl ToolOutcome {
    /// An answer: the structured result, and the same JSON as the text
    /// content for a client that reads only text.
    pub(super) fn answer(structured: Value) -> Self {
        Self { text: structured.to_string(), structured: Some(structured), is_error: false }
    }

    /// A failure explained by `message`.
    pub(super) fn failure(message: impl Into<String>) -> Self {
        Self { text: message.into(), structured: None, is_error: true }
    }

    /// A failure explained by `message` that also has a structured part.
    pub(super) fn failure_with(message: impl Into<String>, structured: Value) -> Self {
        Self { text: message.into(), structured: Some(structured), is_error: true }
    }

    /// The failure for a project that does not check: the diagnostics of the
    /// check, so the agent sees why there is nothing to report.
    pub(super) fn project_does_not_check(outcome: &CheckOutcome) -> Self {
        let diagnostics = outcome.document()["diagnostics"].clone();
        let count = diagnostics.as_array().map_or(0, Vec::len);
        Self::failure_with(
            format!(
                "the project does not check ({count} diagnostics): fix them first; they are in structuredContent.diagnostics"
            ),
            json!({ "diagnostics": diagnostics }),
        )
    }

    /// The `result` of the `tools/call` response.
    pub(super) fn into_result(self) -> Value {
        let mut result = json!({
            "content": [{ "type": "text", "text": self.text }],
            "isError": self.is_error,
        });
        if let Some(structured) = self.structured {
            result["structuredContent"] = structured;
        }
        result
    }
}
