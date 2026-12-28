//! The call hierarchy: the verb or the method at a place, the calls that name it and the calls that
//! it makes. A call names what the analysis recorded for it (REQ-DIAG-0036), and a call without a
//! record names each verb and method that it can name (REQ-DIAG-0037).

use serde_json::{Value, json};

use crate::ast::Program;
use crate::lexer::{SourceSpan, Token, TokenKind, scan};
use crate::parser::parse;
use crate::project::check::OpenSources;
use crate::target::TargetSpec;

use super::definition::{
    DefinitionLocation, PackageKnowledge, find_definitions, find_definitions_in_workspace,
    identifier_span,
};
use super::documents::DocumentStore;
use super::module_scope::source_for_path;
use super::navigation::{
    DocumentSources, MAX_NAVIGATION_RESULTS, declaration_identity, range, text_position,
};
use super::position::{LineIndex, LspRange};
use super::role_methods::methods_of;
use super::uri::file_uri_to_path;

/// The kinds that the protocol gives a function and a method.
const FUNCTION: u8 = 12;
const METHOD: u8 = 6;

/// A declaration of a text that a call can enter.
struct Callable {
    name: String,
    kind: u8,
    span: SourceSpan,
    name_span: SourceSpan,
    /// `Actus verb`, or the role or the performance that holds a method.
    detail: String,
}

impl Callable {
    fn item(&self, uri: &str, source: &str) -> Value {
        json!({
            "name": self.name,
            "kind": self.kind,
            "uri": uri,
            "range": range(source, self.span),
            "selectionRange": range(source, self.name_span),
        })
    }
}

/// The declarations of `program`, whose text is `source`, in the order of the text; a role holds
/// its methods and a performance those of its type.
fn callables_of(source: &str, program: &Program) -> Vec<Callable> {
    let mut callables = Vec::new();
    for declaration in &program.declarations {
        if let Some((name, span, _)) = declaration_identity(declaration)
            && let Some(name_span) = identifier_span(source, span, name)
        {
            let detail = "Actus verb".to_owned();
            callables.push(Callable { name: name.into(), kind: FUNCTION, span, name_span, detail });
        }
        callables.extend(methods_of(declaration).into_iter().filter_map(|method| {
            Some(Callable {
                name: method.name.to_owned(),
                kind: METHOD,
                span: method.span,
                name_span: identifier_span(source, method.span, method.name)?,
                detail: method.holder,
            })
        }));
    }
    callables
}

/// The item at the position: one, or each verb and method that a call without a record can name.
pub(super) fn prepare(params: &Value, store: &DocumentStore, target: &TargetSpec) -> Value {
    let Some((uri, position)) = text_position(params) else { return Value::Array(Vec::new()) };
    let Some(document) = store.get(&uri) else { return Value::Array(Vec::new()) };
    let source = &document.text;
    let offset = LineIndex::new(source).byte_offset(source, &position);
    let Some(name) = offset.and_then(|offset| identifier_at(source, offset)) else {
        return Value::Array(Vec::new());
    };
    let definitions = find_definitions_in_workspace(&uri, source, &position, store, target);
    let overlays = store.source_overlays();
    let methods = definitions.iter().filter_map(|one| method_at(one, &overlays));
    let mut items = methods.collect::<Vec<_>>();
    if items.is_empty() || items.len() < definitions.len() {
        // A verb is found in the document alone.
        let callables = parse(scan(source).0).map(|program| callables_of(source, &program));
        let verb = callables
            .unwrap_or_default()
            .into_iter()
            .find(|callable| callable.name == name && callable.kind == FUNCTION);
        if let Some(verb) = verb {
            items.insert(0, with_detail(&verb, &uri, source));
        }
    }
    Value::Array(items)
}

fn with_detail(callable: &Callable, uri: &str, source: &str) -> Value {
    let mut item = callable.item(uri, source);
    let start = LineIndex::new(source).position(source, callable.span.start);
    item["detail"] = Value::String(callable.detail.clone());
    item["_span"] = json!({ "start": start });
    item
}

/// The item of the method that is declared at `location`, if it is one.
fn method_at(location: &DefinitionLocation, overlays: &OpenSources) -> Option<Value> {
    let source = source_for_path(&file_uri_to_path(&location.uri)?, overlays)?;
    let callables = callables_of(&source, &parse(scan(&source).0).ok()?);
    let method = callables.into_iter().find(|callable| {
        callable.kind == METHOD && range(&source, callable.name_span) == location.range
    })?;
    Some(with_detail(&method, &location.uri, &source))
}

pub(super) fn incoming(params: &Value, store: &DocumentStore, target: &TargetSpec) -> Value {
    let Some(item) = params.get("item") else { return Value::Array(Vec::new()) };
    let Some(name) = item.get("name").and_then(Value::as_str) else {
        return Value::Array(Vec::new());
    };
    let wanted = item_location(item);
    let overlays = store.source_overlays();
    let mut calls = Vec::new();
    for (uri, source) in store.document_sources() {
        let Ok(program) = parse(scan(&source).0) else { continue };
        let callables = callables_of(&source, &program);
        let knowledge = PackageKnowledge::of_text(store, &uri, target);
        for call in call_spans(&source, SourceSpan::new(0, source.len()), Some(name)) {
            let position = LineIndex::new(&source).position(&source, call.start);
            let named = find_definitions(&uri, &source, &position, &overlays, &knowledge);
            // A callee that is not found is in a file that nothing opened: its name is all there is.
            let is_wanted = named.is_empty()
                || wanted.as_ref().is_none_or(|wanted| named.iter().any(|one| wanted.is(one)));
            let Some(caller) = enclosing(&callables, call.start).filter(|_| is_wanted) else {
                continue;
            };
            let from = caller.item(&uri, &source);
            calls.push(json!({"from": from, "fromRanges": [range(&source, call)]}));
            if calls.len() == MAX_NAVIGATION_RESULTS {
                return Value::Array(calls);
            }
        }
    }
    Value::Array(calls)
}

pub(super) fn outgoing(params: &Value, store: &DocumentStore, target: &TargetSpec) -> Value {
    let Some(item) = params.get("item") else { return Value::Array(Vec::new()) };
    let Some(uri) = item.get("uri").and_then(Value::as_str) else {
        return Value::Array(Vec::new());
    };
    let Some(source) = store.get(uri).map(|document| document.text.as_str()) else {
        return Value::Array(Vec::new());
    };
    let Some(name) = item.get("name").and_then(Value::as_str) else {
        return Value::Array(Vec::new());
    };
    let Ok(program) = parse(scan(source).0) else { return Value::Array(Vec::new()) };
    let wanted = item_location(item);
    let mut callables = callables_of(source, &program);
    callables.retain(|callable| callable.name == name);
    let at_item = callables.iter().find(|callable| {
        wanted.as_ref().is_some_and(|wanted| wanted.range == range(source, callable.name_span))
    });
    let Some(caller) = at_item.or(callables.first()) else { return Value::Array(Vec::new()) };
    let itself = ItemLocation { uri: uri.to_owned(), range: range(source, caller.name_span) };
    let knowledge = PackageKnowledge::of_text(store, uri, target);
    let overlays = store.source_overlays();
    let mut calls = Vec::new();
    for call in call_spans(source, caller.span, None) {
        let Some(callee) = identifier_at(source, call.start) else { continue };
        let position = LineIndex::new(source).position(source, call.start);
        for named in find_definitions(uri, source, &position, &overlays, &knowledge) {
            if itself.is(&named) {
                continue;
            }
            let kind = method_at(&named, &overlays).map_or(FUNCTION, |_| METHOD);
            let to = json!({"name": callee, "kind": kind, "uri": named.uri, "range": named.range, "selectionRange": named.range});
            calls.push(json!({"to": to, "fromRanges": [range(source, call)]}));
        }
    }
    calls.truncate(MAX_NAVIGATION_RESULTS);
    Value::Array(calls)
}

/// The place of the name of an item that the client gives back.
struct ItemLocation {
    uri: String,
    range: LspRange,
}

impl ItemLocation {
    fn is(&self, location: &DefinitionLocation) -> bool {
        self.uri == location.uri && self.range == location.range
    }
}

fn item_location(item: &Value) -> Option<ItemLocation> {
    let uri = item.get("uri")?.as_str()?.to_owned();
    let range = serde_json::from_value(item.get("selectionRange")?.clone()).ok()?;
    Some(ItemLocation { uri, range })
}

/// The verb or the method whose body holds `offset`.
fn enclosing(callables: &[Callable], offset: usize) -> Option<&Callable> {
    let holds = |callable: &&Callable| (callable.span.start..=callable.span.end).contains(&offset);
    callables.iter().find(holds)
}

fn identifier_at(source: &str, offset: usize) -> Option<String> {
    scan(source).0.into_iter().find_map(|token| match token.kind {
        TokenKind::Identifier(name) if token.span.start <= offset && offset <= token.span.end => {
            Some(name)
        }
        _ => None,
    })
}

/// The names in `place` that a call writes in front of its arguments, those of `name` when it is
/// given. The name after `verb` declares a verb and calls none.
fn call_spans(source: &str, place: SourceSpan, name: Option<&str>) -> Vec<SourceSpan> {
    let tokens = scan(source).0;
    let called = tokens.windows(2).enumerate().filter_map(|(index, window)| {
        let Token { kind: TokenKind::Identifier(value), span } = &window[0] else { return None };
        let is_wanted = name.is_none_or(|name| name == value);
        let is_call = matches!(window[1].kind, TokenKind::LeftParen);
        let declares = index > 0 && matches!(tokens[index - 1].kind, TokenKind::Verb);
        let is_inside = place.start <= span.start && span.end <= place.end;
        (is_wanted && is_call && !declares && is_inside).then_some(*span)
    });
    called.take(MAX_NAVIGATION_RESULTS).collect()
}
