use std::io::{self, Write};

use serde_json::{Value, json};

use crate::ast::{GenericParam, IntrinsicKind, Param, TopLevelDecl, TypeName};
use crate::lexer::{SourceSpan, Token, TokenKind, scan};
use crate::parser::parse;
use crate::project::check::OpenSources;

use super::methods::MethodSignatures;
use crate::lsp::editor::cancellation::CancellationToken;
use crate::lsp::editor::completion::role_name;
use crate::lsp::editor::definition::PackageKnowledge;
use crate::lsp::editor::documents::DocumentStore;
use crate::lsp::editor::hover::contract_documentation;
use crate::lsp::editor::position::{LineIndex, LspPosition};
use crate::lsp::editor::protocol::ResponseMetadata;
use crate::target::TargetSpec;

pub(in crate::lsp) fn dispatch<W: Write>(
    params: Value,
    store: &DocumentStore,
    target: &TargetSpec,
    output: &mut W,
    id: Option<Value>,
    metadata: ResponseMetadata,
    cancellation: Option<&CancellationToken>,
) -> io::Result<()> {
    if stale_document(&params, store) {
        let metadata = ResponseMetadata { result_state: "stale", ..metadata };
        return crate::lsp::editor::server::respond(
            output,
            id,
            Value::Null,
            metadata,
            cancellation,
        );
    }
    let result = signature_help(&params, store, target);
    crate::lsp::editor::server::respond(output, id, result, metadata, cancellation)
}

fn stale_document(params: &Value, store: &DocumentStore) -> bool {
    let Some(document) = params.get("textDocument") else { return false };
    let Some(uri) = document.get("uri").and_then(Value::as_str) else { return false };
    let Some(version) = document.get("version").and_then(Value::as_i64) else { return false };
    store.get(uri).is_some_and(|current| current.version != version)
}

fn signature_help(params: &Value, store: &DocumentStore, target: &TargetSpec) -> Value {
    let Some(uri) =
        params.get("textDocument").and_then(|doc| doc.get("uri")).and_then(Value::as_str)
    else {
        return Value::Null;
    };
    let Some(document) = store.get(uri) else { return Value::Null };
    let Some(position) = params
        .get("position")
        .and_then(|value| serde_json::from_value::<LspPosition>(value.clone()).ok())
    else {
        return Value::Null;
    };
    let Some(call) = call_context(&document.text, &position) else { return Value::Null };
    let knowledge = PackageKnowledge::of_document(store, uri, target);
    let overlays = store.source_overlays();
    let document = (uri, document.text.as_str());
    let Some(signatures) = signatures_of(&call, document, &overlays, &knowledge, target) else {
        return Value::Null;
    };
    json!({
        "signatures": signatures,
        "activeSignature": 0,
        "activeParameter": call.active_parameter,
    })
}

/// The signatures of the callee of `call`, which `document`, a URI and its text, writes; without a
/// record of the call, of every callee that is possible.
/// REQ-DIAG-0036, REQ-DIAG-0037
fn signatures_of(
    call: &CallContext,
    (uri, text): (&str, &str),
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
    target: &TargetSpec,
) -> Option<Vec<Value>> {
    match &call.namespace {
        Some(namespace) => super::imports::imported_signature(
            uri,
            text,
            namespace,
            &call.callee,
            overlays,
            knowledge,
        )
        .or_else(|| find_signatures(text, &call.callee, target)),
        None => match super::methods::method_signatures(uri, text, call, overlays, knowledge) {
            MethodSignatures::Recorded(signature) => Some(vec![signature]),
            MethodSignatures::Possible(methods) => {
                let verbs = find_signatures(text, &call.callee, target);
                let all = verbs.into_iter().flatten().chain(methods).collect::<Vec<_>>();
                (!all.is_empty()).then_some(all)
            }
        },
    }
}

/// The call that the cursor is in.
pub(super) struct CallContext {
    /// The module that the callee is written after, `left` of `left::make(`.
    namespace: Option<String>,
    pub(super) callee: String,
    /// The place of the callee.
    pub(super) span: SourceSpan,
    /// Whether the call has no participant yet, so that it can still write any.
    pub(super) is_empty: bool,
    active_parameter: u32,
}

/// The call that the cursor is in, with the parameter under the cursor.
fn call_context(source: &str, position: &LspPosition) -> Option<CallContext> {
    let tokens = scan(source).0;
    let offset = LineIndex::new(source).byte_offset(source, position)?;
    let open_index = tokens.iter().rposition(|token| {
        token.span.start <= offset && matches!(token.kind, TokenKind::LeftParen)
    })?;
    let Token { kind: TokenKind::Identifier(callee), span } =
        tokens.get(open_index.checked_sub(1)?)?.clone()
    else {
        return None;
    };
    if matches!(
        tokens.get(open_index.checked_sub(2)?).map(|token| &token.kind),
        Some(TokenKind::Verb | TokenKind::Extern)
    ) {
        return None;
    }
    let namespace = match open_index.checked_sub(3).map(|index| &tokens[index..open_index - 1]) {
        Some([qualifier, separator]) if matches!(separator.kind, TokenKind::ColonColon) => {
            match &qualifier.kind {
                TokenKind::Identifier(name) => Some(name.clone()),
                _ => None,
            }
        }
        _ => None,
    };
    let active_parameter = active_parameter(&tokens[open_index + 1..], offset);
    let next = tokens.get(open_index + 1).map(|token| &token.kind);
    let is_empty = matches!(next, None | Some(TokenKind::RightParen | TokenKind::Eof));
    Some(CallContext { namespace, callee, span, is_empty, active_parameter })
}

fn active_parameter(tokens: &[Token], offset: usize) -> u32 {
    let mut depth = 0_u32;
    let mut commas = 0_u32;
    for token in tokens {
        if token.span.start > offset {
            break;
        }
        match token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket => depth = depth.saturating_sub(1),
            TokenKind::Comma if depth == 0 => commas += 1,
            _ => {}
        }
    }
    commas
}

fn find_signatures(source: &str, name: &str, target: &TargetSpec) -> Option<Vec<Value>> {
    if let Some(signatures) = intrinsic_signatures(name) {
        return Some(signatures);
    }
    let program =
        crate::semantic::filter_program_for_target_checked(&parse(scan(source).0).ok()?, target)
            .ok()?;
    program.declarations.iter().find_map(|declaration| match declaration {
        TopLevelDecl::Verb(verb) if verb.name == name => Some(vec![callable_signature(
            &verb.name,
            &verb.generic_parameters,
            &verb.params,
            verb.return_type.as_ref(),
            contract_documentation(verb.doc.as_deref(), verb.contract.as_ref()).as_deref(),
        )]),
        TopLevelDecl::ExternalVerb(verb) if verb.name == name => Some(vec![callable_signature(
            &verb.name,
            &verb.generic_parameters,
            &verb.params,
            verb.return_type.as_ref(),
            contract_documentation(verb.doc.as_deref(), verb.contract.as_ref()).as_deref(),
        )]),
        _ => None,
    })
}

fn intrinsic_signatures(name: &str) -> Option<Vec<Value>> {
    match name {
        "print" | "println" | "eprint" | "eprintln" => Some(labelled_print_signatures(name)),
        "append" => Some(vec![intrinsic_signature(
            IntrinsicKind::Append,
            &["Buffer", "u8"],
            " -> Int",
            "Appends one byte to the buffer in place; the value is 1 when the byte was appended and 0 when it was not.",
        )]),
        "copy" => Some(vec![intrinsic_signature(
            IntrinsicKind::Copy,
            &["scalar"],
            " -> scalar",
            "Explicitly reuses an integer or boolean scalar or a `meta copy` struct, enum or pack.",
        )]),
        _ => None,
    }
}

/// The signature of an intrinsic with the labels and roles of the table that the checker binds its
/// arguments by (BUG-0259); `types` holds the type each parameter accepts, in the order of the
/// table, and a scalar value is written without a role.
fn intrinsic_signature(
    kind: IntrinsicKind,
    types: &[&str],
    output: &str,
    documentation: &str,
) -> Value {
    let spec = kind.spec();
    let parameters = spec
        .parameters
        .iter()
        .zip(spec.roles)
        .zip(types)
        .map(|((name, role), ty)| {
            let role = role.as_ref().map_or(String::new(), |role| format!("{} ", role_name(role)));
            (format!("{role}{name}: {ty}"), (*ty).to_owned())
        })
        .collect::<Vec<_>>();
    let labels = parameters.iter().map(|(label, _)| label.as_str()).collect::<Vec<_>>();
    signature_value(
        &format!("{}({}){output}", spec.name, labels.join(", ")),
        documentation,
        &parameters,
    )
}

/// REQ-STD-0003: a console call has no value, so its signatures show none.
fn labelled_print_signatures(name: &str) -> Vec<Value> {
    let mut signatures = Vec::new();
    for (label, ty) in [
        ("string", "String"),
        ("int", "Int"),
        ("byte", "u8"),
        ("bool", "Bool"),
        ("buffer", "Buffer"),
    ] {
        signatures.push(signature_value(
            &format!("{name}({label}: {ty})"),
            "Writes one typed value through the standard output channel.",
            &[(format!("{label}: {ty}"), ty.to_owned())],
        ));
    }
    for (label, ty) in [("int", "Int"), ("bool", "Bool")] {
        signatures.push(signature_value(
            &format!("{name}(format: String, {label}: {ty})"),
            "Writes one formatted integer or boolean value.",
            &[
                ("format: String".to_owned(), "String".to_owned()),
                (format!("{label}: {ty}"), ty.to_owned()),
            ],
        ));
    }
    signatures
}

pub(super) fn callable_signature(
    name: &str,
    generic_parameters: &[GenericParam],
    params: &[Param],
    return_type: Option<&crate::ast::ReturnType>,
    documentation: Option<&str>,
) -> Value {
    let parameters = params.iter().map(parameter_label).collect::<Vec<_>>();
    let label = format!(
        "{name}{}({}){}",
        generic_label(generic_parameters),
        parameters.iter().map(|(label, _)| label.as_str()).collect::<Vec<_>>().join(", "),
        return_label(return_type)
    );
    signature_value(&label, documentation.unwrap_or(""), &parameters)
}

fn generic_label(parameters: &[GenericParam]) -> String {
    if parameters.is_empty() {
        return String::new();
    }
    let parameters = parameters.iter().map(generic_parameter_label).collect::<Vec<_>>();
    format!("[{}]", parameters.join(", "))
}

fn generic_parameter_label(parameter: &GenericParam) -> String {
    let bounds = parameter.bounds.iter().map(type_label).collect::<Vec<_>>();
    if bounds.is_empty() {
        parameter.name.clone()
    } else {
        format!("{}: {}", parameter.name, bounds.join(" + "))
    }
}

fn parameter_label(parameter: &Param) -> (String, String) {
    let role = role_name(&parameter.role);
    let ty = type_label(&parameter.ty);
    (format!("{role} {}: {ty}", parameter.name), format!("{}: {ty}", parameter.name))
}

fn signature_value(label: &str, documentation: &str, parameters: &[(String, String)]) -> Value {
    json!({
        "label": label,
        "documentation": documentation,
        "parameters": parameters.iter().map(|(label, _)| json!({"label": label})).collect::<Vec<_>>(),
    })
}

fn return_label(return_type: Option<&crate::ast::ReturnType>) -> String {
    return_type.map_or_else(String::new, |value| format!(" -> {}", type_label(&value.ty)))
}

fn type_label(ty: &TypeName) -> String {
    if ty.arguments.is_empty() {
        return ty.name.clone();
    }
    format!("{}[{}]", ty.name, ty.arguments.iter().map(type_label).collect::<Vec<_>>().join(", "))
}
