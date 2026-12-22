//! The `binding_state` tool: the bindings in view at a line, with their type
//! and ownership state at that place.

use serde_json::{Value, json};

use crate::mcp::protocol::RpcError;
use crate::project::check::{BindingLookupError, ConformanceMode, FactsRequest, run_project_facts};

use super::arguments::Arguments;
use super::binding_json::binding_json;
use super::confinement::Refusal;
use super::outcome::ToolOutcome;
use super::overlays::{FileText, read_files};
use super::project_input::{governing_entry, input_for, overlay_set, source_file};
use super::schema::{files_property, object, project_path_property, tool_description};
use super::tool_context::ToolContext;

pub(super) const NAME: &str = "binding_state";

const DESCRIPTION: &str = "The bindings in view at a line of a source file, with their role, type, ownership and access state at that place. The state is the state at the place asked about, not at the end of the verb: a binding that a call moves is `active` on the line before the call and `moved` after it, and `changed_by` names the construct that changed it. Without `column` the place is the end of the line. The project must check; if it does not, the result is an error result whose structured content lists the diagnostics. Read-only.";

pub(super) fn descriptor() -> Value {
    tool_description(
        NAME,
        "Binding state at a place",
        DESCRIPTION,
        object(
            &json!({
                "path": project_path_property("The .act file, relative to the server root."),
                "line": { "type": "integer", "minimum": 1, "description": "The 1-based line." },
                "column": { "type": "integer", "minimum": 1, "description": "The 1-based character column. Default: the end of the line." },
                "path_root": project_path_property("A project directory or entry file to analyze instead of the whole project whose Actus.toml governs `path`."),
                "files": files_property(),
            }),
            &["path", "line"],
        ),
        json!({
            "type": "object",
            "properties": {
                "file": { "type": "string" },
                "line": { "type": "integer" },
                "column": { "type": "integer" },
                "bindings": { "type": "array", "items": binding_schema() },
                "diagnostics": { "type": "array", "items": { "type": "object" }, "description": "Present only when the project does not check." },
            },
        }),
    )
}

fn binding_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "role": { "enum": ["erg", "abs", "dat", "ins"] },
            "type": { "type": "string" },
            "ownership": { "enum": ["active", "partially_moved", "moved", "dropped"] },
            "access": { "enum": ["mutable", "frozen", "suspended"] },
            "moved_fields": { "type": "array", "items": { "type": "string" } },
            "declared_at": { "type": "object" },
            "changed_by": { "type": ["object", "null"] },
        },
        "required": ["name", "role", "type", "ownership", "access", "declared_at", "changed_by"],
    })
}

struct BindingStateArguments {
    path: String,
    line: usize,
    column: Option<usize>,
    path_root: Option<String>,
    files: Vec<FileText>,
}

pub(super) fn call(context: &ToolContext, arguments: &Value) -> Result<ToolOutcome, RpcError> {
    let arguments = Arguments::read(arguments, &["path", "line", "column", "path_root", "files"])?;
    let request = BindingStateArguments {
        path: arguments.required_string("path")?.to_owned(),
        line: arguments.required_position("line")?,
        column: arguments.optional_position("column")?,
        path_root: arguments.optional_string("path_root")?.map(str::to_owned),
        files: read_files(&arguments)?,
    };
    Ok(run(context, &request).unwrap_or_else(|refusal| ToolOutcome::failure(refusal.0)))
}

fn run(context: &ToolContext, request: &BindingStateArguments) -> Result<ToolOutcome, Refusal> {
    let confinement = &context.confinement;
    let overlays = overlay_set(confinement, &request.files)?;
    let file = source_file(confinement, &request.path, &overlays)?;
    let target = match &request.path_root {
        Some(root) => confinement.existing(root)?,
        None => match governing_entry(&file, &context.policy) {
            Some(Ok(entry)) => entry,
            Some(Err(outcome)) => return Ok(ToolOutcome::project_does_not_check(&outcome)),
            None => file.clone(),
        },
    };
    if file.is_dir() {
        return Ok(ToolOutcome::failure(format!(
            "`{}` is a directory; `path` must be a source file",
            request.path
        )));
    }
    let input = match input_for(&target, ConformanceMode::Standard, &context.policy) {
        Ok(input) => input,
        Err(outcome) => return Ok(ToolOutcome::project_does_not_check(&outcome)),
    };
    let facts = match run_project_facts(&FactsRequest {
        input: Some(input),
        overlays,
        policy: context.policy.clone(),
    }) {
        Ok(facts) => facts,
        Err(outcome) => return Ok(ToolOutcome::project_does_not_check(&outcome)),
    };
    Ok(match facts.bindings_at(&file, request.line, request.column) {
        Ok(bindings) => ToolOutcome::answer(answer(&file, request, &bindings)),
        Err(error) => ToolOutcome::failure(lookup_message(error, request)),
    })
}

fn answer(
    file: &std::path::Path,
    request: &BindingStateArguments,
    bindings: &[crate::project::check::BindingReport],
) -> Value {
    let mut answer = json!({
        "file": file.display().to_string(),
        "line": request.line,
        "bindings": bindings.iter().map(binding_json).collect::<Vec<_>>(),
    });
    if let Some(column) = request.column {
        answer["column"] = json!(column);
    }
    answer
}

fn lookup_message(error: BindingLookupError, request: &BindingStateArguments) -> String {
    match error {
        BindingLookupError::UnknownFile => format!(
            "`{}` is not part of the analyzed project, or has no bindings: check that the project reaches it from its entry file, or pass `path_root`",
            request.path
        ),
        BindingLookupError::OutOfRange => match request.column {
            Some(column) => {
                format!("line {} column {column} is outside `{}`", request.line, request.path)
            }
            None => format!("line {} is outside `{}`", request.line, request.path),
        },
    }
}
