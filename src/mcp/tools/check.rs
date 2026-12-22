//! The `check` tool: the diagnostics of a project.

use serde_json::{Value, json};

use crate::mcp::protocol::RpcError;
use crate::project::check::{CheckRequest, ConformanceMode, run_project_check};

use super::arguments::Arguments;
use super::confinement::Refusal;
use super::outcome::ToolOutcome;
use super::overlays::{FileText, read_files};
use super::project_input::{input_for, overlay_set};
use super::schema::{files_property, object, project_path_property, tool_description};
use super::tool_context::ToolContext;

pub(super) const NAME: &str = "check";

const DESCRIPTION: &str = "Check a project the way `actus check --format json` does and return its document: `success`, and every diagnostic with its code, message, file, line, column and the fixes that apply. A fix has an `applicability`; apply only `safe` fixes without asking. A program with errors is a normal result with `success` false, not an error result. Pass `files` to check unsaved text. Nothing is written, and a missing Actus.lock is reported, not created.";

pub(super) fn descriptor() -> Value {
    tool_description(
        NAME,
        "Check a project",
        DESCRIPTION,
        object(
            &json!({
                "path": project_path_property("A project directory or a .act file, relative to the server root. Default: the root, which must be a project."),
                "strict": { "type": "boolean", "description": "Also run the strict conformance checks (documentation, source size, package metadata)." },
                "files": files_property(),
            }),
            &[],
        ),
        json!({
            "type": "object",
            "description": "The `check` document of `actus check --format json`.",
            "properties": {
                "schema_version": { "type": "integer" },
                "command": { "const": "check" },
                "input": { "type": "string" },
                "strict": { "type": "boolean" },
                "success": { "type": "boolean" },
                "diagnostics": { "type": "array", "items": { "type": "object" } },
            },
            "required": ["schema_version", "command", "input", "strict", "success", "diagnostics"],
        }),
    )
}

struct CheckArguments {
    path: String,
    mode: ConformanceMode,
    files: Vec<FileText>,
}

pub(super) fn call(context: &ToolContext, arguments: &Value) -> Result<ToolOutcome, RpcError> {
    let arguments = Arguments::read(arguments, &["path", "strict", "files"])?;
    let request = CheckArguments {
        path: arguments.optional_string("path")?.unwrap_or(".").to_owned(),
        mode: if arguments.optional_flag("strict")?.unwrap_or(false) {
            ConformanceMode::Strict
        } else {
            ConformanceMode::Standard
        },
        files: read_files(&arguments)?,
    };
    Ok(run(context, request).unwrap_or_else(|refusal| ToolOutcome::failure(refusal.0)))
}

fn run(context: &ToolContext, request: CheckArguments) -> Result<ToolOutcome, Refusal> {
    let confinement = &context.confinement;
    let overlays = overlay_set(confinement, &request.files)?;
    let target = confinement.existing(&request.path)?;
    let outcome = match input_for(&target, request.mode, &context.policy) {
        Ok(input) => run_project_check(&CheckRequest {
            input: Some(input),
            mode: request.mode,
            overlays,
            policy: context.policy.clone(),
        }),
        Err(outcome) => outcome,
    };
    Ok(ToolOutcome::answer(outcome.document()))
}
