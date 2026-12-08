//! The pieces of a tool description that every tool shares.

use serde_json::{Value, json};

/// The description of one tool. Every tool but `package_add` (which sets its
/// own annotations) is read-only, deterministic and closed: it never changes
/// anything, asks the same question the same way twice, and reads nothing but
/// the project below the server's root (the package tools are marked
/// open-world with [`open_world`]).
pub(super) fn tool_description(
    name: &str,
    title: &str,
    description: &str,
    input_schema: Value,
    output_schema: Value,
) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": input_schema,
        "outputSchema": output_schema,
        "annotations": {
            "title": title,
            "readOnlyHint": true,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": false,
        },
    })
}

/// Marks a description as one of a tool that reads beyond the project: the
/// package tools read a registry's catalog over the network.
pub(super) fn open_world(mut description: Value) -> Value {
    description["annotations"]["openWorldHint"] = json!(true);
    description
}

/// An object schema that allows only the properties it lists.
pub(super) fn object(properties: &Value, required: &[&str]) -> Value {
    let mut schema = json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": false,
    });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

/// The `files` property: the unsaved text of source files.
pub(super) fn files_property() -> Value {
    json!({
        "type": "array",
        "description": "Unsaved files. Each entry gives the text of one .act file, which replaces the file on disk for this call; nothing is written. The path is relative to the server root and must stay inside it.",
        "items": object(
            &json!({
                "path": { "type": "string", "description": "The .act file, relative to the server root." },
                "text": { "type": "string", "description": "The full text of the file." },
            }),
            &["path", "text"],
        ),
    })
}

/// The `path` property of the tools that read a project: a project directory
/// or a source file.
pub(super) fn project_path_property(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}
