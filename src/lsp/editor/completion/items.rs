use serde_json::json;

use super::scope::{CompletionScope, scope_at};
use crate::ast::TopLevelDecl;
use crate::lexer::{SourceSpan, TokenKind, scan};
use crate::lsp::editor::cancellation::CancellationToken;
use crate::lsp::editor::documents::DocumentStore;
use crate::lsp::editor::position::{LineIndex, LspPosition};
use crate::lsp::editor::uri::file_uri_to_path;
use crate::project::check::OpenSources;
use crate::target::TargetSpec;

pub(in crate::lsp) struct Context<'a> {
    pub(in crate::lsp) target: &'a TargetSpec,
    pub(in crate::lsp) document_version: Option<i64>,
    pub(in crate::lsp) store: &'a DocumentStore,
    pub(in crate::lsp) cancellation: Option<&'a CancellationToken>,
}

pub(in crate::lsp) fn items(
    uri: &str,
    source: Option<&str>,
    overlays: &OpenSources,
    position: Option<&LspPosition>,
    context: Context<'_>,
) -> serde_json::Value {
    if context.cancellation.is_some_and(CancellationToken::checkpoint) {
        return serde_json::Value::Array(Vec::new());
    }
    let offset = source
        .zip(position)
        .and_then(|(text, value)| LineIndex::new(text).byte_offset(text, value));
    let scope = source.and_then(|text| scope_at(uri, text, offset, &context));
    if let (Some(text), Some(value), Some(scope)) = (source, position, &scope)
        && let Some(members) = super::members::member_items(uri, text, value, scope, overlays)
    {
        return serde_json::Value::Array(members);
    }
    let mut labels = builtin_labels();
    let mut semantic_items = Vec::new();
    labels.extend((1..=128).map(|width| format!("u{width}")));
    labels.extend((1..=128).map(|width| format!("i{width}")));
    if let (Some(text), Some(scope)) = (source, &scope) {
        let cursor = Cursor { text, position, offset };
        extend_program_items(&mut labels, &mut semantic_items, uri, overlays, &cursor, scope);
    }
    let replacement =
        source.and_then(|text| position.and_then(|value| replacement_range(text, value)));
    let labelled = labels.into_iter().map(|label| label_item(uri, context.document_version, label));
    let mut items = labelled.collect::<Vec<_>>();
    items.extend(semantic_items);
    if let Some(range) = replacement {
        for item in &mut items {
            item["textEdit"] = json!({"range": range, "newText": item["label"]});
        }
    }
    serde_json::Value::Array(items)
}

fn label_item(uri: &str, version: Option<i64>, label: String) -> serde_json::Value {
    json!({
        "label": label,
        "kind": completion_kind(&label),
        "detail": completion_detail(&label),
        "data": {"uri": uri, "symbol": label, "version": version},
    })
}

/// The program filtered for the target, with its names resolved without a
/// compilation plan: completion reads a document, not a plan.
pub(super) fn resolved_program(
    program: &crate::ast::Program,
    target: &TargetSpec,
) -> Option<crate::ast::Program> {
    let mut resolved = crate::semantic::filter_program_for_target_checked(program, target).ok()?;
    resolve_names(&mut resolved);
    Some(resolved)
}

/// The names of a program resolved without a compilation plan, for a program of
/// another module that completion reads.
pub(super) fn resolve_names(program: &mut crate::ast::Program) {
    crate::modules::DeclarationRegistry::resolve_standalone(program);
}

/// Where the cursor is in the text of the document.
struct Cursor<'a> {
    text: &'a str,
    position: Option<&'a LspPosition>,
    offset: Option<usize>,
}

/// The names the program around the cursor offers: its own declarations,
/// those of the sibling files of its directory module, the public items of
/// its imports and its bindings. After `namespace::` only the public items of
/// that import are offered.
fn extend_program_items(
    labels: &mut Vec<String>,
    semantic_items: &mut Vec<serde_json::Value>,
    uri: &str,
    overlays: &OpenSources,
    cursor: &Cursor<'_>,
    scope: &CompletionScope,
) {
    let namespace =
        cursor.position.and_then(|position| namespace_before_cursor(cursor.text, position));
    let imported = crate::lsp::editor::module_scope::imported_public_symbols(
        uri,
        &scope.program,
        overlays,
        namespace.as_deref(),
    );
    if namespace.is_some() && !imported.is_empty() {
        labels.clear();
        labels.extend(imported);
        return;
    }
    labels.extend(crate::lsp::editor::module_scope::internal_symbols(&scope.program));
    if let Some(path) = file_uri_to_path(uri) {
        let siblings = crate::lsp::editor::sibling_declarations::declared_names(
            &path,
            overlays,
            scope.analysis.as_deref(),
        );
        for name in siblings {
            if !labels.contains(&name) {
                labels.push(name);
            }
        }
    }
    labels.extend(imported);
    if let Some(offset) = cursor.offset {
        semantic_items.extend(scope.binding_items(offset));
    }
    semantic_items.extend(pack_items(&scope.program));
    for declaration in &scope.program.declarations {
        if let TopLevelDecl::Pack(pack) = declaration {
            labels.push(pack.name.clone());
            labels.extend(pack.fields.iter().map(|field| field.name.clone()));
        }
    }
}

fn completion_kind(label: &str) -> u8 {
    match label {
        "true" | "false" => 17,
        _ => 25,
    }
}

fn completion_detail(label: &str) -> &'static str {
    match label {
        "true" | "false" => "Actus Boolean literal",
        "Int" | "Bool" | "Char" | "String" | "Buffer" | "Array" | "Arena" | "Boxed" | "Option"
        | "Result" | "Map" | "Usize" | "Void" | "f32" | "f64" => "Actus type",
        _ => "Actus symbol",
    }
}

fn pack_items(program: &crate::ast::Program) -> Vec<serde_json::Value> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Pack(pack) => Some(pack),
            _ => None,
        })
        .flat_map(|pack| {
            let storage = std::iter::once(json!({
                "label": pack.storage_name,
                "kind": 5,
                "detail": format!(
                    "pack {} storage: {} [{}]",
                    pack.name,
                    pack.storage.type_name().canonical_key(),
                    pack_storage_detail(&pack.storage),
                ),
                "data": {"kind": "pack-storage", "pack": pack.name, "symbol": pack.storage_name},
            }));
            let fields = pack.fields.iter().map(|field| {
                let width_detail = if field.ty.name == "Array" && field.ty.arguments.len() == 2 {
                    let element = field.ty.arguments[0].canonical_key();
                    let count = &field.ty.arguments[1].name;
                    format!("{element} x {count}")
                } else {
                    field.ty.canonical_key()
                };
                json!({
                    "label": field.name,
                    "kind": 5,
                    "detail": format!(
                        "pack {} field: {} {}: {} [offset: {}, width: {}]",
                        pack.name, role_name(&field.role), field.name, field.ty.canonical_key(),
                        field.offset, width_detail,
                    ),
                    "data": {"kind": "pack-field", "pack": pack.name, "symbol": field.name},
                })
            });
            storage.chain(fields)
        })
        .collect()
}

fn pack_storage_detail(storage: &crate::ast::PackStorage) -> String {
    match storage {
        crate::ast::PackStorage::ByteArray { capacity, element, .. } => {
            let bits =
                crate::ast::primitive_type(&element.name).and_then(|primitive| match primitive {
                    crate::ast::PrimitiveType::Integer { width, .. } => {
                        Some(u64::from(width).saturating_mul(*capacity))
                    }
                    _ => None,
                });
            bits.map_or_else(
                || format!("{capacity} bytes"),
                |value| format!("{capacity} bytes, {value} bits"),
            )
        }
        crate::ast::PackStorage::Scalar(type_name) => crate::ast::primitive_type(&type_name.name)
            .and_then(|primitive| match primitive {
                crate::ast::PrimitiveType::Integer { width, .. } => Some(format!("{width} bits")),
                _ => None,
            })
            .unwrap_or_else(|| "storage width unavailable".to_owned()),
    }
}

pub(super) fn format_type_name(type_name: &crate::ast::TypeName) -> String {
    if type_name.arguments.is_empty() {
        return type_name.name.clone();
    }
    format!(
        "{}[{}]",
        type_name.name,
        type_name.arguments.iter().map(format_type_name).collect::<Vec<_>>().join(", ")
    )
}

pub(in crate::lsp::editor) fn role_name(role: &crate::ast::Role) -> &'static str {
    match role {
        crate::ast::Role::Erg => "erg",
        crate::ast::Role::Abs => "abs",
        crate::ast::Role::Dat => "dat",
        crate::ast::Role::Ins => "ins",
    }
}

pub(super) fn ownership_name(state: &crate::semantic::OwnershipState) -> &'static str {
    match state {
        crate::semantic::OwnershipState::Active => "Active",
        crate::semantic::OwnershipState::PartiallyMoved { .. } => "PartiallyMoved",
        crate::semantic::OwnershipState::Moved => "Moved",
        crate::semantic::OwnershipState::Dropped => "Dropped",
    }
}

pub(super) fn access_name(state: &crate::semantic::AccessState) -> &'static str {
    match state {
        crate::semantic::AccessState::Mutable => "Mutable",
        crate::semantic::AccessState::Frozen { .. } => "Frozen",
        crate::semantic::AccessState::Suspended { .. } => "Suspended",
    }
}

pub(in crate::lsp) fn resolve_item(
    item: &mut serde_json::Value,
    store: &crate::lsp::editor::documents::DocumentStore,
    target: &TargetSpec,
) -> bool {
    let Some(data) = item.get("data") else { return false };
    let Some(uri) = data.get("uri").and_then(serde_json::Value::as_str) else { return false };
    let Some(symbol) = data.get("symbol").and_then(serde_json::Value::as_str) else {
        return false;
    };
    let Some(document) = store.get(uri) else { return true };
    if data
        .get("version")
        .and_then(serde_json::Value::as_i64)
        .is_some_and(|version| version != document.version)
    {
        return true;
    }
    let Some(span) = identifier_span(&document.text, symbol) else { return false };
    let position = LineIndex::new(&document.text).position(&document.text, span.start);
    if let Some(info) = crate::lsp::editor::hover::find_hover(
        uri,
        &document.text,
        &position,
        &store.source_overlays(),
        target,
        None,
    ) {
        item["documentation"] = json!({"kind": "markdown", "value": info.contents});
        item["detail"] = json!("Resolved Actus symbol");
        item["data"]["sourceRange"] = json!(info.range);
    }
    false
}

fn replacement_range(source: &str, position: &LspPosition) -> Option<serde_json::Value> {
    let offset = LineIndex::new(source).byte_offset(source, position)?;
    let start = scan(source)
        .0
        .into_iter()
        .filter_map(|token| {
            (token.span.start <= offset && offset <= token.span.end)
                .then_some(matches!(token.kind, TokenKind::Identifier(_)).then_some(token.span))
                .flatten()
        })
        .next()
        .map_or(offset, |span| span.start);
    let index = LineIndex::new(source);
    Some(json!({"start": index.position(source, start), "end": index.position(source, offset)}))
}

fn namespace_before_cursor(source: &str, position: &LspPosition) -> Option<String> {
    let offset = LineIndex::new(source).byte_offset(source, position)?;
    let tokens = scan(source).0;
    let separator = tokens.iter().position(|token| {
        matches!(token.kind, TokenKind::ColonColon)
            && token.span.start <= offset.saturating_add(1)
            && token.span.end.saturating_add(1) >= offset
    })?;
    let TokenKind::Identifier(namespace) = &tokens.get(separator.checked_sub(1)?)?.kind else {
        return None;
    };
    Some(namespace.clone())
}

fn identifier_span(source: &str, name: &str) -> Option<SourceSpan> {
    scan(source).0.into_iter().find_map(|token| match token.kind {
        TokenKind::Identifier(value) if value == name => Some(token.span),
        _ => None,
    })
}

fn builtin_labels() -> Vec<String> {
    vec![
        "pack".to_owned(),
        "layout".to_owned(),
        "fields".to_owned(),
        "at".to_owned(),
        "little".to_owned(),
        "big".to_owned(),
        "f32".to_owned(),
        "f64".to_owned(),
        "Void".to_owned(),
        "Int".to_owned(),
        "Bool".to_owned(),
        "true".to_owned(),
        "false".to_owned(),
        "Char".to_owned(),
        "String".to_owned(),
        "Buffer".to_owned(),
        "Array".to_owned(),
        "Arena".to_owned(),
        "Boxed".to_owned(),
        "Option".to_owned(),
        "Result".to_owned(),
        "Map".to_owned(),
        "Usize".to_owned(),
        "erg".to_owned(),
        "abs".to_owned(),
        "dat".to_owned(),
        "ins".to_owned(),
        "copy".to_owned(),
        "as".to_owned(),
        "<".to_owned(),
        "<=".to_owned(),
        ">".to_owned(),
        ">=".to_owned(),
        "==".to_owned(),
        "!=".to_owned(),
        "%".to_owned(),
        "&&".to_owned(),
        "||".to_owned(),
        "&".to_owned(),
        "|".to_owned(),
        "^".to_owned(),
        "~".to_owned(),
        "<<".to_owned(),
        ">>".to_owned(),
    ]
}
