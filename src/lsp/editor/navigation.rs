use std::io::{self, Write};

use serde_json::{Value, json};

use crate::ast::TopLevelDecl;
use crate::lexer::{SourceSpan, Token, TokenKind, scan};
use crate::parser::parse;

use super::cancellation::CancellationToken;
use super::definition::{
    NamedPlace, PackageKnowledge, find_definition, find_named, identifier_span,
};
use super::documents::{Document, DocumentStore};
use super::position::{LineIndex, LspPosition, LspRange};
use super::protocol::ResponseMetadata;
use crate::target::TargetSpec;

pub(super) const MAX_NAVIGATION_RESULTS: usize = 512;

pub(in crate::lsp) fn dispatch<W: Write>(
    method: &str,
    id: Option<Value>,
    params: Value,
    (store, target): (&DocumentStore, &TargetSpec),
    output: &mut W,
    metadata: ResponseMetadata,
    cancellation: Option<&CancellationToken>,
) -> io::Result<()> {
    if navigation_is_stale(&params, store) {
        let metadata = ResponseMetadata { result_state: "stale", ..metadata };
        super::server::respond(output, id, empty_result(method), metadata, cancellation)?;
        return Ok(());
    }
    let result = match method {
        "textDocument/declaration"
        | "textDocument/typeDefinition"
        | "textDocument/implementation" => definition_like(method, params, store, target),
        "textDocument/references" => references(params, store, target),
        "textDocument/documentSymbol" => document_symbols(params, store),
        "workspace/symbol" => workspace_symbols(params, store),
        "textDocument/prepareCallHierarchy" => {
            super::call_hierarchy::prepare(&params, store, target)
        }
        "callHierarchy/incomingCalls" => super::call_hierarchy::incoming(&params, store, target),
        "callHierarchy/outgoingCalls" => super::call_hierarchy::outgoing(&params, store, target),
        _ => return Ok(()),
    };
    super::server::respond(output, id, result, metadata, cancellation)?;
    Ok(())
}

fn navigation_is_stale(params: &Value, store: &DocumentStore) -> bool {
    let Some(uri) = document_uri(params) else { return false };
    let Some(version) = params
        .get("textDocument")
        .and_then(|document| document.get("version"))
        .and_then(Value::as_i64)
    else {
        return false;
    };
    store.get(&uri).is_some_and(|document| document.version != version)
}

fn empty_result(_method: &str) -> Value {
    Value::Array(Vec::new())
}

fn definition_like(
    method: &str,
    params: Value,
    store: &DocumentStore,
    target: &TargetSpec,
) -> Value {
    let Some((uri, position)) = text_position(&params) else { return Value::Null };
    let Some(document) = store.get(&uri) else { return Value::Null };
    let overlays = store.source_overlays();
    let knowledge = PackageKnowledge::of_text(store, &uri, target);
    let found = find_definition(&uri, &document.text, &position, &overlays, &knowledge);
    let result = found.map(|location| {
        let mut value = json!({"uri": location.uri, "range": location.range});
        if let Some(documentation) = location.documentation {
            value["documentation"] = Value::String(documentation);
        }
        value
    });
    if method == "textDocument/implementation" {
        return result.map_or(Value::Array(Vec::new()), |location| Value::Array(vec![location]));
    }
    result.unwrap_or(Value::Null)
}

/// The places that name the declaration at the position. A place that can name several declarations
/// is not among them.
///
/// REQ-DIAG-0036, REQ-DIAG-0037
fn references(params: Value, store: &DocumentStore, target: &TargetSpec) -> Value {
    let Some((uri, position)) = text_position(&params) else { return Value::Array(Vec::new()) };
    let Some(document) = store.get(&uri) else { return Value::Array(Vec::new()) };
    let overlays = store.source_overlays();
    let knowledge = PackageKnowledge::of_text(store, &uri, target);
    let named = find_named(&uri, &document.text, &position, &overlays, &knowledge);
    let Some(NamedPlace::One { declaration: wanted, .. }) = named else {
        return Value::Array(Vec::new());
    };
    let mut locations = Vec::new();
    for (document_uri, source) in store.document_sources() {
        let knowledge = PackageKnowledge::of_text(store, &document_uri, target);
        for token in identifier_tokens(&source) {
            let TokenKind::Identifier(_) = token.kind else { continue };
            let token_position = LineIndex::new(&source).position(&source, token.span.start);
            let named = find_named(&document_uri, &source, &token_position, &overlays, &knowledge);
            let Some(NamedPlace::One { declaration, .. }) = named else { continue };
            if declaration.uri != wanted.uri || declaration.range != wanted.range {
                continue;
            }
            locations.push(json!({"uri": document_uri, "range": range(&source, token.span)}));
            if locations.len() == MAX_NAVIGATION_RESULTS {
                return Value::Array(locations);
            }
        }
    }
    Value::Array(locations)
}

fn document_symbols(params: Value, store: &DocumentStore) -> Value {
    let Some(uri) = document_uri(&params) else { return Value::Array(Vec::new()) };
    let Some(document) = store.get(&uri) else { return Value::Array(Vec::new()) };
    Value::Array(symbols_for_source(&uri, &document.text))
}

fn workspace_symbols(params: Value, store: &DocumentStore) -> Value {
    let query = params.get("query").and_then(Value::as_str).unwrap_or_default();
    let mut symbols = store
        .document_sources()
        .into_iter()
        .flat_map(|(uri, source)| symbols_for_source(&uri, &source))
        .filter(|symbol| {
            symbol.get("name").and_then(Value::as_str).is_some_and(|name| {
                query.is_empty() || name.to_ascii_lowercase().contains(&query.to_ascii_lowercase())
            })
        })
        .collect::<Vec<_>>();
    symbols.sort_by_key(|symbol| {
        (
            symbol.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
            symbol.get("uri").and_then(Value::as_str).unwrap_or_default().to_owned(),
        )
    });
    symbols.truncate(MAX_NAVIGATION_RESULTS);
    Value::Array(symbols)
}

fn symbols_for_source(uri: &str, source: &str) -> Vec<Value> {
    let Ok(program) = parse(scan(source).0) else { return Vec::new() };
    program.declarations.iter().filter_map(|declaration| {
        let (name, span, kind) = declaration_identity(declaration)?;
        let selection = identifier_span(source, span, name)?;
        Some(json!({"name": name, "kind": kind, "uri": uri, "range": range(source, span), "selectionRange": range(source, selection)}))
    }).take(MAX_NAVIGATION_RESULTS).collect()
}

pub(super) fn declaration_identity(declaration: &TopLevelDecl) -> Option<(&str, SourceSpan, u8)> {
    match declaration {
        TopLevelDecl::Verb(value) => Some((&value.name, value.span, 12)),
        TopLevelDecl::ExternalVerb(value) => Some((&value.name, value.span, 12)),
        TopLevelDecl::Struct(value) => Some((&value.name, value.span, 23)),
        TopLevelDecl::Pack(value) => Some((&value.name, value.span, 23)),
        TopLevelDecl::Enum(value) => Some((&value.name, value.span, 5)),
        TopLevelDecl::Role(value) => Some((&value.name, value.span, 11)),
        _ => None,
    }
}

pub(super) fn text_position(params: &Value) -> Option<(String, LspPosition)> {
    let uri = document_uri(params)?;
    let position = serde_json::from_value(params.get("position")?.clone()).ok()?;
    Some((uri, position))
}

fn document_uri(params: &Value) -> Option<String> {
    params
        .get("textDocument")
        .and_then(|document| document.get("uri"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn identifier_tokens(source: &str) -> Vec<Token> {
    scan(source)
        .0
        .into_iter()
        .filter(|token| matches!(token.kind, TokenKind::Identifier(_)))
        .take(MAX_NAVIGATION_RESULTS)
        .collect()
}

pub(super) fn range(source: &str, span: SourceSpan) -> LspRange {
    let index = LineIndex::new(source);
    LspRange { start: index.position(source, span.start), end: index.position(source, span.end) }
}

pub(super) trait DocumentSources {
    fn document_sources(&self) -> Vec<(String, String)>;
}

impl DocumentSources for DocumentStore {
    fn document_sources(&self) -> Vec<(String, String)> {
        self.documents_snapshot()
            .into_iter()
            .map(|(uri, Document { text, .. })| (uri, text))
            .collect()
    }
}
