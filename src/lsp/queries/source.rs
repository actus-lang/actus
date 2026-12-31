use std::io::{self, Write};

use serde_json::{Value, json};

use super::cancellation::CancellationToken;
use super::documents::DocumentStore;
use super::formatting::{format_document, organize_imports};
use super::protocol::ResponseMetadata;
use super::query_handlers::stale_version;
use super::quick_fixes::quick_fixes;
use crate::target::TargetSpec;

pub(in crate::lsp) struct Context<'a, W> {
    pub(in crate::lsp) store: &'a DocumentStore,
    pub(in crate::lsp) target: &'a TargetSpec,
    pub(in crate::lsp) output: &'a mut W,
    pub(in crate::lsp) metadata: ResponseMetadata,
    pub(in crate::lsp) cancellation: Option<&'a CancellationToken>,
}

pub(in crate::lsp) fn dispatch<W: Write>(
    method: &str,
    id: Option<Value>,
    params: Value,
    mut context: Context<'_, W>,
) -> io::Result<()> {
    match method {
        "textDocument/codeAction" => code_action(id, params, &mut context),
        "textDocument/codeLens" => code_lens(id, params, &mut context),
        "actus/run" => run_workflow(id, params, &mut context),
        _ => Ok(()),
    }
}

fn code_action(
    id: Option<Value>,
    params: Value,
    context: &mut Context<'_, impl Write>,
) -> io::Result<()> {
    let store = context.store;
    let output = &mut *context.output;
    let mut metadata = context.metadata.clone();
    let cancellation = context.cancellation;
    let Some(uri) =
        params.get("textDocument").and_then(|document| document.get("uri")).and_then(Value::as_str)
    else {
        return super::server::respond(output, id, json!([]), metadata, cancellation);
    };
    let requested = params
        .get("textDocument")
        .and_then(|document| document.get("version"))
        .and_then(Value::as_i64);
    let Some(document) = store.get(uri) else {
        metadata.result_state = "unsupported";
        return super::server::respond(output, id, json!([]), metadata, cancellation);
    };
    if stale_version(document.version, requested) {
        metadata.result_state = "stale";
        return super::server::respond(output, id, json!([]), metadata, cancellation);
    }
    let only = requested_kinds(&params);
    let mut actions = Vec::new();
    if kind_is_requested(&only, "quickfix") {
        actions.extend(quick_fixes(&params, uri, &document.text, store, context.target));
    }
    if kind_is_requested(&only, "source") {
        match source_actions(uri, &document.text) {
            Some(source) => actions.extend(source),
            None if actions.is_empty() => metadata.result_state = "invalid",
            None => {}
        }
    }
    super::server::respond(output, id, Value::Array(actions), metadata, cancellation)
}

/// The `source.format` and `source.organizeImports` actions, or `None` when
/// the document does not parse and cannot be formatted.
fn source_actions(uri: &str, text: &str) -> Option<Vec<Value>> {
    let (range, new_text) = format_document(text)?;
    let format_action = json!({"title":"Format document","kind":"source.format","edit":{"changes":{uri:[{"range":range,"newText":new_text}]}}});
    let mut actions = vec![format_action];
    if let Some((range, new_text)) = organize_imports(text) {
        actions.push(json!({"title":"Organize imports and facade opens","kind":"source.organizeImports","edit":{"changes":{uri:[{"range":range,"newText":new_text}]}}}));
    }
    Some(actions)
}

/// The kinds of `context.only`, or `None` when the client did not restrict them.
fn requested_kinds(params: &Value) -> Option<Vec<&str>> {
    let only = params.get("context")?.get("only")?.as_array()?;
    Some(only.iter().filter_map(Value::as_str).collect())
}

/// Whether the client wants actions of `family` (`quickfix` or `source`): it
/// sent no restriction, or one of its kinds is the family or a kind inside it.
fn kind_is_requested(only: &Option<Vec<&str>>, family: &str) -> bool {
    only.as_ref().is_none_or(|kinds| {
        kinds.iter().any(|kind| {
            *kind == family || kind.strip_prefix(family).is_some_and(|rest| rest.starts_with('.'))
        })
    })
}

pub(in crate::lsp) fn rename(
    id: Option<Value>,
    params: Value,
    (store, target): (&DocumentStore, &TargetSpec),
    output: &mut impl Write,
    mut metadata: ResponseMetadata,
    cancellation: Option<&CancellationToken>,
    prepare: bool,
) -> io::Result<()> {
    let document = params.get("textDocument");
    let stale = document
        .and_then(|document| document.get("uri"))
        .and_then(Value::as_str)
        .zip(document.and_then(|document| document.get("version")).and_then(Value::as_i64))
        .is_some_and(|(uri, version)| {
            store.get(uri).is_some_and(|current| current.version != version)
        });
    if stale {
        metadata.result_state = "stale";
        let result = if prepare { Value::Null } else { json!({"changes": {}}) };
        return super::server::respond(output, id, result, metadata, cancellation);
    }
    let result = if prepare {
        super::rename::prepare(&params, store, target)
    } else {
        super::rename::rename(&params, store, target)
    };
    super::server::respond(output, id, result, metadata, cancellation)
}

fn code_lens(
    id: Option<Value>,
    params: Value,
    context: &mut Context<'_, impl Write>,
) -> io::Result<()> {
    let store = context.store;
    let target = context.target;
    let output = &mut *context.output;
    let metadata = context.metadata.clone();
    let cancellation = context.cancellation;
    let Some(uri) =
        params.get("textDocument").and_then(|value| value.get("uri")).and_then(Value::as_str)
    else {
        return empty_code_lens(output, id, metadata, cancellation, "available");
    };
    let Some(document) = store.get(uri) else {
        return empty_code_lens(output, id, metadata, cancellation, "unsupported");
    };
    if requested_version(&params).is_some_and(|version| version != document.version) {
        return empty_code_lens(output, id, metadata, cancellation, "stale");
    }
    let result =
        super::code_lens::entry_lenses(uri, &document.text, document.version, store, target);
    super::server::respond(output, id, result, metadata, cancellation)
}

fn run_workflow(
    id: Option<Value>,
    params: Value,
    context: &mut Context<'_, impl Write>,
) -> io::Result<()> {
    let store = context.store;
    let target = context.target;
    let output = &mut *context.output;
    let mut metadata = context.metadata.clone();
    let cancellation = context.cancellation;
    let result = super::workflow::run(&params, store, target, &mut metadata, cancellation);
    super::server::respond(output, id, result, metadata, cancellation)
}

fn empty_code_lens(
    output: &mut impl Write,
    id: Option<Value>,
    metadata: ResponseMetadata,
    cancellation: Option<&CancellationToken>,
    result_state: &'static str,
) -> io::Result<()> {
    let metadata = ResponseMetadata { result_state, ..metadata };
    super::server::respond(output, id, json!([]), metadata, cancellation)
}

fn requested_version(params: &Value) -> Option<i64> {
    params.get("textDocument").and_then(|document| document.get("version")).and_then(Value::as_i64)
}
