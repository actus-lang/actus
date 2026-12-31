//! The `signature` tool: what a verb takes and gives back.

use serde_json::{Value, json};

use crate::mcp::protocol::RpcError;
use crate::project::check::{
    ConformanceMode, FoundVerb, SignatureRequest, VerbSignature, run_project_signatures,
};

use super::arguments::Arguments;
use super::binding_json::role_label;
use super::confinement::Refusal;
use super::outcome::ToolOutcome;
use super::overlays::{FileText, read_files};
use super::project_input::{input_for, overlay_set};
use super::schema::{files_property, object, project_path_property, tool_description};
use super::tool_context::ToolContext;

pub(super) const NAME: &str = "signature";

const DESCRIPTION: &str = "The signature of a verb: its parameters with their ownership roles (erg, abs, dat, ins) and types, its return type, its documentation block and contract, and where it is declared. The name may be qualified by the end of its module path, as in `geometry::area` or `std::io::read_line`; a name that several verbs share returns every match. The methods of roles are verbs too: `Counter::bump` gives the method as the role `Counter` declares it and as each type performs it. It searches the verbs of the project and of the modules the project imports, the standard library among them. No match is an error result. Read-only.";

pub(super) fn descriptor() -> Value {
    tool_description(
        NAME,
        "Signature of a verb",
        DESCRIPTION,
        object(
            &json!({
                "name": { "type": "string", "description": "A verb name, optionally qualified: `area`, `geometry::area`, `std::io::read_line`." },
                "path": project_path_property("A project directory or a .act file, relative to the server root. Default: the root, which must be a project."),
                "files": files_property(),
            }),
            &["name"],
        ),
        json!({
            "type": "object",
            "properties": {
                "matches": { "type": "array", "items": match_schema() },
                "diagnostics": { "type": "array", "items": { "type": "object" }, "description": "Present only when the project does not check." },
            },
        }),
    )
}

fn match_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "package": { "type": "string" },
            "module": { "type": "string", "description": "The module path that declares the verb, as an importer writes it; empty for the root module of the package." },
            "role": { "type": ["string", "null"], "description": "The role whose method the verb is; null for a verb of a module." },
            "performer": { "type": ["string", "null"], "description": "The type that performs the method; null for a method as its role declares it." },
            "visibility": { "enum": ["open", "private"] },
            "external": { "type": "boolean" },
            "generic_parameters": { "type": "array", "items": { "type": "string" } },
            "parameters": { "type": "array", "items": { "type": "object" } },
            "returns": { "type": ["string", "null"] },
            "documentation": { "type": ["string", "null"] },
            "contract": { "type": "array", "items": { "type": "object" } },
            "source_path": { "type": "string" },
            "line": { "type": "integer" },
            "column": { "type": "integer" },
        },
    })
}

struct SignatureArguments {
    name: String,
    path: String,
    files: Vec<FileText>,
}

pub(super) fn call(context: &ToolContext, arguments: &Value) -> Result<ToolOutcome, RpcError> {
    let arguments = Arguments::read(arguments, &["name", "path", "files"])?;
    let request = SignatureArguments {
        name: arguments.required_string("name")?.to_owned(),
        path: arguments.optional_string("path")?.unwrap_or(".").to_owned(),
        files: read_files(&arguments)?,
    };
    Ok(run(context, request).unwrap_or_else(|refusal| ToolOutcome::failure(refusal.0)))
}

fn run(context: &ToolContext, request: SignatureArguments) -> Result<ToolOutcome, Refusal> {
    let confinement = &context.confinement;
    let overlays = overlay_set(confinement, &request.files)?;
    let target = confinement.existing(&request.path)?;
    let input = match input_for(&target, ConformanceMode::Standard, &context.policy) {
        Ok(input) => input,
        Err(outcome) => return Ok(ToolOutcome::project_does_not_check(&outcome)),
    };
    let signature_request = SignatureRequest {
        input: Some(input),
        overlays,
        policy: context.policy.clone(),
        name: request.name,
    };
    Ok(match run_project_signatures(&signature_request) {
        Err(outcome) => ToolOutcome::project_does_not_check(&outcome),
        Ok(found) if found.is_empty() => ToolOutcome::failure(format!(
            "no verb named `{}` in the project or the modules it imports",
            signature_request.name
        )),
        Ok(found) => ToolOutcome::answer(json!({
            "matches": found.iter().map(match_json).collect::<Vec<_>>(),
        })),
    })
}

fn match_json(found: &FoundVerb) -> Value {
    let verb: &VerbSignature = &found.signature;
    json!({
        "name": verb.name,
        "package": verb.package,
        "module": verb.module,
        "role": found.role,
        "performer": found.performer,
        "visibility": if verb.open { "open" } else { "private" },
        "external": verb.external,
        "generic_parameters": verb.generic_parameters,
        "parameters": verb.parameters.iter().map(|parameter| json!({
            "name": parameter.name,
            "role": role_label(&parameter.role),
            "type": parameter.type_name,
        })).collect::<Vec<_>>(),
        "returns": verb.returns,
        "documentation": verb.documentation,
        "contract": verb.contract.iter().map(|section| json!({
            "section": section.section,
            "text": section.text,
        })).collect::<Vec<_>>(),
        "source_path": verb.path.display().to_string(),
        "line": verb.line,
        "column": verb.column,
    })
}
