use std::io::{self, Write};
use std::sync::Arc;

use serde_json::Value;

use super::cancellation::{CancellationRegistry, CancellationToken};
use super::diagnostics::analyze_stored_document;
use super::documents::DocumentStore;
use super::progress;
use super::protocol::{
    DidChangeParams, DidOpenParams, ErrorResponse, JsonRpcError, Notification,
    PublishDiagnosticsParams, Request, Response, ResponseMetadata,
};
use super::protocol_contract::{SessionState, response_metadata};
use super::published::ProducedDiagnostics;
use super::query_bounds::MAX_RESPONSE_BYTES;
use super::request_dispatch::{dispatch_request, is_expensive};
use super::transport::{spawn_reader, write_message};
use crate::target::TargetSpec;

pub fn run_stdio() -> io::Result<()> {
    let mut output = io::stdout().lock();
    let cancellations = Arc::new(CancellationRegistry::default());
    let messages = spawn_reader(Arc::clone(&cancellations));
    let mut store = DocumentStore::with_load_policy(crate::configuration::LoadPolicy::ignore(
        crate::packages::registry::RegistryContext::from_environment(true),
    ));
    let mut target = TargetSpec::host().expect("host target must be supported");
    let mut state = SessionState::default();
    while let Ok(message) = messages.recv() {
        let request = match serde_json::from_slice::<Request>(&message) {
            Ok(request) => request,
            Err(error) => {
                eprintln!("actus lsp: invalid JSON-RPC message: {error}");
                continue;
            }
        };
        let request_id = request.id.clone();
        let request_params = request.params.clone();
        let cancellation = cancellations.token(request_id.as_ref());
        match handle_request(
            request,
            &mut store,
            &mut target,
            &mut state,
            &mut output,
            cancellation.as_ref(),
        ) {
            Ok(true) => break,
            Ok(false) => {}
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                if let Some(id) = request_id {
                    let metadata = response_metadata(&target, &request_params, &store);
                    write_error(&mut output, id, -32602, error.to_string(), metadata)?;
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn handle_request(
    request: Request,
    store: &mut DocumentStore,
    target: &mut TargetSpec,
    state: &mut SessionState,
    output: &mut impl Write,
    cancellation: Option<&CancellationToken>,
) -> io::Result<bool> {
    let metadata = response_metadata(target, &request.params, store);
    if canceled_request(&request, output, metadata.clone(), cancellation)? {
        return Ok(false);
    }
    if *state == SessionState::ShuttingDown && request.method != "exit" {
        return write_lifecycle_error(output, request.id, "server is shutting down", metadata);
    }
    let progress_token = if is_expensive(&request.method) {
        request.id.as_ref().map(|id| progress::begin(output, id)).transpose()?
    } else {
        None
    };
    if let Some(token) = progress_token.as_deref() {
        progress::report(output, token, "compiler-backed query")?;
    }
    let result = dispatch_request(request, store, target, state, output, cancellation);
    if let Some(token) = progress_token {
        progress::finish(output, &token, cancellation.is_some_and(CancellationToken::is_canceled))?;
    }
    result
}

fn canceled_request(
    request: &Request,
    output: &mut impl Write,
    metadata: ResponseMetadata,
    cancellation: Option<&CancellationToken>,
) -> io::Result<bool> {
    if !cancellation.is_some_and(CancellationToken::is_canceled) {
        return Ok(false);
    }
    if let Some(id) = request.id.clone() {
        write_error(output, id, -32800, "request canceled".to_owned(), metadata)?;
    }
    Ok(true)
}

pub(in crate::lsp) fn open_document(
    params: Value,
    store: &mut DocumentStore,
    target: &TargetSpec,
    output: &mut impl Write,
) -> io::Result<()> {
    let params = serde_json::from_value::<DidOpenParams>(params).map_err(invalid_params)?;
    if let Err(error) = store.open(
        params.text_document.uri.clone(),
        params.text_document.version,
        params.text_document.text,
    ) {
        eprintln!("actus lsp: {error}");
        return Ok(());
    }
    publish(output, &params.text_document.uri, store, target)
}

pub(in crate::lsp) fn change_document(
    params: Value,
    store: &mut DocumentStore,
    target: &TargetSpec,
    output: &mut impl Write,
) -> io::Result<()> {
    let params = serde_json::from_value::<DidChangeParams>(params).map_err(invalid_params)?;
    let changes = params.content_changes.into_iter().map(Into::into).collect::<Vec<_>>();
    if let Err(error) =
        store.change(&params.text_document.uri, params.text_document.version, &changes)
    {
        eprintln!("actus lsp: {error}");
        return Ok(());
    }
    publish(output, &params.text_document.uri, store, target)
}

pub(in crate::lsp) fn close_document(
    params: Value,
    store: &mut DocumentStore,
    output: &mut impl Write,
) -> io::Result<()> {
    let Some(uri) =
        params.get("textDocument").and_then(|document| document.get("uri")).and_then(Value::as_str)
    else {
        return Ok(());
    };
    store.close(uri);
    // The document's own URI is published again even if it produced nothing:
    // closing clears it, unless another open document still has a diagnostic
    // for it. The files its analysis produced diagnostics for follow.
    let mut touched = store.published_mut().forget(uri);
    touched.push(uri.to_owned());
    touched.sort();
    touched.dedup();
    for target in touched {
        publish_shown(output, &target, store)?;
    }
    Ok(())
}

/// Analyzes the document `uri` and publishes the diagnostics of every file the
/// analysis produced, then publishes again the documents whose diagnostics for
/// `uri` were produced from the text it had before.
fn publish(
    output: &mut impl Write,
    uri: &str,
    store: &mut DocumentStore,
    target: &TargetSpec,
) -> io::Result<()> {
    publish_analysis(output, uri, store, target)?;
    for dependent in store.published_mut().dependents_of(uri) {
        publish_analysis(output, &dependent, store, target)?;
    }
    Ok(())
}

/// Records what the analysis of the document `uri` produced and publishes
/// every URI it touched (the document's own URI always, even without
/// diagnostics), in URI order.
fn publish_analysis(
    output: &mut impl Write,
    uri: &str,
    store: &mut DocumentStore,
    target: &TargetSpec,
) -> io::Result<()> {
    let Some(text) = store.get(uri).map(|document| document.text.clone()) else {
        return Ok(());
    };
    let analyzed = analyze_stored_document(store, uri, &text, target);
    let mut produced = ProducedDiagnostics::new();
    produced.insert(uri.to_owned(), analyzed.own);
    produced.extend(analyzed.others);
    for touched in store.published_mut().record(uri, produced) {
        publish_shown(output, &touched, store)?;
    }
    Ok(())
}

/// Publishes the diagnostics shown for `uri`, with the version of the open
/// document when there is one.
fn publish_shown(output: &mut impl Write, uri: &str, store: &mut DocumentStore) -> io::Result<()> {
    let version = store.get(uri).map(|document| document.version);
    let diagnostics = store.published_mut().shown(uri);
    write_message(
        output,
        &serde_json::to_value(Notification {
            jsonrpc: "2.0",
            method: "textDocument/publishDiagnostics",
            params: PublishDiagnosticsParams { uri: uri.to_owned(), version, diagnostics },
        })
        .map_err(invalid_params)?,
    )
}

pub(in crate::lsp) fn configure_target(
    params: &Value,
    target: &mut TargetSpec,
    store: &mut DocumentStore,
) {
    let requested = params
        .get("initializationOptions")
        .and_then(|options| options.get("target"))
        .and_then(Value::as_str)
        .or_else(|| params.get("target").and_then(Value::as_str));
    let Some(requested) = requested else { return };
    if let Ok(parsed) = TargetSpec::parse(requested) {
        *target = parsed;
        store.set_target(target);
    }
}

pub(in crate::lsp) fn respond(
    output: &mut impl Write,
    id: Option<Value>,
    result: Value,
    actus: ResponseMetadata,
    cancellation: Option<&CancellationToken>,
) -> io::Result<()> {
    let Some(id) = id else { return Ok(()) };
    if cancellation.is_some_and(CancellationToken::is_canceled) {
        return write_error(output, id, -32800, "request canceled".to_owned(), actus);
    }
    let fallback_metadata = ResponseMetadata { result_state: "partial", ..actus.clone() };
    let response = serde_json::to_value(Response { jsonrpc: "2.0", id, result, actus })
        .map_err(invalid_params)?;
    let encoded = serde_json::to_vec(&response).map_err(invalid_params)?;
    if encoded.len() > MAX_RESPONSE_BYTES {
        return write_error(
            output,
            response["id"].clone(),
            -32801,
            format!("response exceeds {MAX_RESPONSE_BYTES} byte limit"),
            fallback_metadata,
        );
    }
    write_message(output, &response)
}

pub(in crate::lsp) fn write_error(
    output: &mut impl Write,
    id: Value,
    code: i32,
    message: String,
    actus: ResponseMetadata,
) -> io::Result<()> {
    let result_state = match code {
        -32601 => "unsupported",
        -32800 | -32801 => "partial",
        _ => "invalid",
    };
    let actus = ResponseMetadata { result_state, ..actus };
    let response =
        ErrorResponse { jsonrpc: "2.0", id, error: JsonRpcError { code, message }, actus };
    write_message(output, &serde_json::to_value(response).map_err(invalid_params)?)
}

pub(in crate::lsp) fn write_lifecycle_error(
    output: &mut impl Write,
    id: Option<Value>,
    message: &str,
    actus: ResponseMetadata,
) -> io::Result<bool> {
    if let Some(id) = id {
        write_error(output, id, -32600, message.to_owned(), actus)?;
    }
    Ok(false)
}

pub(in crate::lsp) fn invalid_params(error: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
