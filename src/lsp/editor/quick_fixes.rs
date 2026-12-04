//! LSP quick fixes: the fixes of `actus check --format json` as code actions
//! (ADR-0127), so the person in an editor gets the fix an agent gets.
//!
//! Nothing here decides what a fix is. The compiler computes the fixes
//! (`stored_document_diagnostics`) and this module only places them: it selects the
//! diagnostics a request asks about and turns each byte span into an LSP range
//! with the line index of the edited file, in UTF-16 units like every other
//! response of the server.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::diagnostics::{DiagnosticFix, FixApplicability, FixEdit};
use crate::target::TargetSpec;

use super::diagnostics::{stored_document_diagnostics, to_lsp_diagnostic};
use super::documents::DocumentStore;
use super::position::{LineIndex, LspPosition, LspRange};
use super::protocol::LspDiagnostic;
use super::uri::{file_uri_to_path, path_to_file_uri};

/// A diagnostic the client sent in `context.diagnostics`; only the identity
/// that matches it to a diagnostic of the server is read.
#[derive(Deserialize)]
struct ClientDiagnostic {
    range: LspRange,
    code: Option<Value>,
}

/// The quick fixes of the document `uri` for the code action `params`.
///
/// The diagnostics are recomputed from the current text of the document, the
/// same analysis the server publishes, so unsaved edits are what the fixes
/// see and no result outlives a document version. A diagnostic is used when
/// its range intersects the requested range and, when the client sent
/// `context.diagnostics`, when one of them is the same diagnostic.
pub(in crate::lsp) fn quick_fixes(
    params: &Value,
    uri: &str,
    source: &str,
    store: &DocumentStore,
    target: &TargetSpec,
) -> Vec<Value> {
    let Some(requested) = params
        .get("range")
        .and_then(|range| serde_json::from_value::<LspRange>(range.clone()).ok())
    else {
        return Vec::new();
    };
    let sent = sent_diagnostics(params);
    let index = LineIndex::new(source);
    let overlays = store.source_overlays();
    let mut actions = Vec::new();
    for diagnostic in stored_document_diagnostics(store, uri, source, target) {
        let published = to_lsp_diagnostic(source, &index, &diagnostic, &overlays);
        if !intersects(&published.range, &requested) || !was_sent(&published, &sent) {
            continue;
        }
        let shown = serde_json::to_value(&published).unwrap_or(Value::Null);
        for fix in diagnostic.fixes() {
            let Some(changes) = workspace_changes(fix, uri, source, &index, store) else {
                continue;
            };
            actions.push(code_action(fix, &shown, changes));
        }
    }
    actions
}

fn code_action(fix: &DiagnosticFix, diagnostic: &Value, changes: BTreeMap<String, Value>) -> Value {
    let mut action = json!({
        "title": fix.title(),
        "kind": "quickfix",
        "diagnostics": [diagnostic],
        "edit": {"changes": changes},
    });
    if fix.applicability() == FixApplicability::Safe {
        action["isPreferred"] = json!(true);
    }
    action
}

fn sent_diagnostics(params: &Value) -> Vec<ClientDiagnostic> {
    params
        .get("context")
        .and_then(|context| context.get("diagnostics"))
        .and_then(Value::as_array)
        .map(|sent| {
            sent.iter()
                .filter_map(|entry| serde_json::from_value::<ClientDiagnostic>(entry.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the client asked about `published`: it sent no diagnostics, or one
/// of them has the same range and code.
fn was_sent(published: &LspDiagnostic, sent: &[ClientDiagnostic]) -> bool {
    sent.is_empty()
        || sent.iter().any(|entry| {
            entry.range == published.range
                && entry.code.as_ref().and_then(Value::as_str) == published.code.as_deref()
        })
}

fn intersects(diagnostic: &LspRange, requested: &LspRange) -> bool {
    let key = |position: &LspPosition| (position.line, position.character);
    key(&diagnostic.start) <= key(&requested.end) && key(&requested.start) <= key(&diagnostic.end)
}

/// The edits of a fix as LSP text edits keyed by document URI, or `None` when
/// an edited file cannot be mapped or an edit does not fit its text.
fn workspace_changes(
    fix: &DiagnosticFix,
    uri: &str,
    source: &str,
    index: &LineIndex,
    store: &DocumentStore,
) -> Option<BTreeMap<String, Value>> {
    let mut changes: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for edit in fix.edits() {
        let (edit_uri, entry) = match edit.source_path() {
            None => (uri.to_owned(), text_edit(edit, source, index)?),
            Some(path) => {
                let edit_uri = path_to_file_uri(Path::new(path));
                let text = file_text(&edit_uri, store)?;
                let entry = text_edit(edit, &text, &LineIndex::new(&text))?;
                (edit_uri, entry)
            }
        };
        changes.entry(edit_uri).or_default().push(entry);
    }
    Some(changes.into_iter().map(|(key, edits)| (key, Value::Array(edits))).collect())
}

fn text_edit(edit: &FixEdit, text: &str, index: &LineIndex) -> Option<Value> {
    let span = edit.span();
    let fits = span.start <= span.end
        && span.end <= text.len()
        && text.is_char_boundary(span.start)
        && text.is_char_boundary(span.end);
    fits.then(|| {
        let range = LspRange {
            start: index.position(text, span.start),
            end: index.position(text, span.end),
        };
        json!({"range": range, "newText": edit.replacement()})
    })
}

/// The text of another edited file: the open document when there is one, the
/// file on disk otherwise.
fn file_text(uri: &str, store: &DocumentStore) -> Option<String> {
    match store.get(uri) {
        Some(document) => Some(document.text.clone()),
        None => fs::read_to_string(file_uri_to_path(uri)?).ok(),
    }
}
