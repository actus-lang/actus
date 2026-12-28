use std::path::Path;

use serde_json::{Value, json};

use crate::lexer::{TokenKind, scan};

use super::definition::{DefinitionLocation, NamedPlace, PackageKnowledge, find_named};
use super::documents::DocumentStore;
use super::package::same_file;
use super::position::{LineIndex, LspPosition, LspRange};
use super::uri::file_uri_to_path;
use crate::target::TargetSpec;

const MAX_RENAME_EDITS: usize = 1024;

pub(in crate::lsp) fn prepare(params: &Value, store: &DocumentStore, target: &TargetSpec) -> Value {
    let Some((uri, source, position)) = request_context(params, store) else {
        return Value::Null;
    };
    let Some(name) = identifier_at(source, &position) else { return Value::Null };
    let knowledge = PackageKnowledge::of_text(store, &uri, target);
    let named = find_named(&uri, source, &position, &store.source_overlays(), &knowledge);
    if !matches!(named, Some(NamedPlace::One { .. })) {
        return Value::Null;
    }
    json!({"range": identifier_range(source, &name, &position), "placeholder": name})
}

/// The edits that give a declaration a new name: at the declaration and at every place of the open
/// documents that names it. There are none while a place has no record and can name the declaration
/// or another one, because the edits would then change the call of another verb or leave one out.
///
/// REQ-DIAG-0036, REQ-DIAG-0037
pub(in crate::lsp) fn rename(params: &Value, store: &DocumentStore, target: &TargetSpec) -> Value {
    let Some(new_name) = params.get("newName").and_then(Value::as_str) else {
        return Value::Null;
    };
    if !valid_identifier(new_name) {
        return Value::Null;
    }
    let Some((uri, source, position)) = request_context(params, store) else {
        return Value::Null;
    };
    let overlays = store.source_overlays();
    let knowledge = PackageKnowledge::of_text(store, &uri, target);
    let named = find_named(&uri, source, &position, &overlays, &knowledge);
    let Some(NamedPlace::One { declaration, declared_in }) = named else { return Value::Null };
    if store.get(&declaration.uri).is_none() || !declared_in.iter().all(|file| is_open(file, store))
    {
        return Value::Null;
    }
    let mut changes = serde_json::Map::new();
    let mut edit_count = 0;
    for (document_uri, document) in store.documents_snapshot() {
        let text = RenamedText {
            uri: &document_uri,
            source: &document.text,
            overlays: &overlays,
            knowledge: PackageKnowledge::of_text(store, &document_uri, target),
        };
        let edits = rename_edits(&text, &declaration, new_name, &mut edit_count);
        let Some(edits) = edits else { return Value::Null };
        if !edits.is_empty() {
            changes.insert(document_uri, Value::Array(edits));
        }
        if edit_count >= MAX_RENAME_EDITS {
            break;
        }
    }
    if edit_count > 0 { json!({"changes": changes}) } else { Value::Null }
}

fn request_context<'a>(
    params: &Value,
    store: &'a DocumentStore,
) -> Option<(String, &'a str, LspPosition)> {
    let document = params.get("textDocument")?;
    let uri = document.get("uri")?.as_str()?.to_owned();
    let version = document.get("version").and_then(Value::as_i64);
    let source_document = store.get(&uri)?;
    if version.is_some_and(|value| value != source_document.version) {
        return None;
    }
    let position = serde_json::from_value(params.get("position")?.clone()).ok()?;
    Some((uri, source_document.text.as_str(), position))
}

/// An open document that can name the renamed declaration.
struct RenamedText<'a> {
    uri: &'a str,
    source: &'a str,
    overlays: &'a crate::project::check::OpenSources,
    knowledge: PackageKnowledge,
}

/// The edits of one document; `None` when a place without a record can name `target` or another
/// declaration.
fn rename_edits(
    text: &RenamedText<'_>,
    target: &DefinitionLocation,
    new_name: &str,
    edit_count: &mut usize,
) -> Option<Vec<Value>> {
    let RenamedText { uri, source, overlays, knowledge } = text;
    let is_target = |one: &DefinitionLocation| one.uri == target.uri && one.range == target.range;
    let mut edits = Vec::new();
    let tokens = scan(source).0;
    for token in tokens {
        if *edit_count >= MAX_RENAME_EDITS {
            break;
        }
        let TokenKind::Identifier(_) = token.kind else { continue };
        let candidate_range = range(source, token.span.start, token.span.end);
        if *uri == target.uri && candidate_range == target.range {
            edits.push(json!({"range": candidate_range, "newText": new_name}));
            *edit_count += 1;
            continue;
        }
        let position = LineIndex::new(source).position(source, token.span.start);
        match find_named(uri, source, &position, overlays, knowledge) {
            Some(NamedPlace::One { declaration, .. }) if is_target(&declaration) => {}
            Some(NamedPlace::Unrecorded(possible)) if possible.iter().any(is_target) => {
                return None;
            }
            _ => continue,
        }
        edits.push(json!({
            "range": candidate_range,
            "newText": new_name,
        }));
        *edit_count += 1;
    }
    Some(edits)
}

fn identifier_at(source: &str, position: &LspPosition) -> Option<String> {
    let offset = LineIndex::new(source).byte_offset(source, position)?;
    scan(source).0.into_iter().find_map(|token| {
        (token.span.start <= offset && offset <= token.span.end).then_some(match token.kind {
            TokenKind::Identifier(name) => Some(name),
            _ => None,
        })?
    })
}

fn identifier_range(source: &str, name: &str, position: &LspPosition) -> LspRange {
    let offset = LineIndex::new(source).byte_offset(source, position).unwrap_or_default();
    scan(source)
        .0
        .into_iter()
        .find_map(|token| {
            matches!(token.kind, TokenKind::Identifier(ref value) if value == name
                && token.span.start <= offset && offset <= token.span.end)
            .then(|| range(source, token.span.start, token.span.end))
        })
        .unwrap_or_else(|| range(source, offset, offset))
}

fn valid_identifier(name: &str) -> bool {
    let tokens = scan(name)
        .0
        .into_iter()
        .filter(|token| !matches!(token.kind, TokenKind::Eof))
        .collect::<Vec<_>>();
    tokens.len() == 1
        && matches!(tokens[0].kind, TokenKind::Identifier(_))
        && tokens[0].span.end == name.len()
}

fn is_open(file: &Path, store: &DocumentStore) -> bool {
    let mut documents = store.documents_snapshot().into_iter();
    documents.any(|(uri, _)| file_uri_to_path(&uri).is_some_and(|open| same_file(&open, file)))
}

fn range(source: &str, start: usize, end: usize) -> LspRange {
    let index = LineIndex::new(source);
    LspRange { start: index.position(source, start), end: index.position(source, end) }
}
