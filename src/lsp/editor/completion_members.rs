//! Completion after a dot: what a name written before `.` offers.
//!
//! `Mode.` offers the variants of the enum `Mode`. `x.` offers the fields of
//! the struct that `x` is, and the verbs whose `self` parameter takes the type
//! of `x`, written in the one call form of ADR-0134, `verb(self: ROLE x, )`,
//! with the role the verb's signature declares; accepting one replaces the
//! text from `x` to the cursor (BUG-0184). Role methods of a `perform` are not
//! offered yet.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::completion::role_name;
use super::completion_scope::CompletionScope;
use super::position::{LineIndex, LspPosition};
use super::sibling_declarations::sibling_programs;
use super::uri::file_uri_to_path;
use crate::ast::{EnumPayload, Program, Stmt, TopLevelDecl};

/// The name written before a dot, and where it starts.
struct DottedName<'a> {
    /// The segments of `a.b` before the last dot.
    segments: Vec<&'a str>,
    /// The byte where the first segment starts.
    start: usize,
}

/// The items for the member being written after a dot at `position`, or
/// `None` when the cursor is not after a dot or the name before it is not
/// known: the ordinary completion is then offered.
pub(super) fn member_items(
    uri: &str,
    source: &str,
    position: &LspPosition,
    scope: &CompletionScope,
    overlays: &HashMap<PathBuf, String>,
) -> Option<Vec<Value>> {
    let offset = LineIndex::new(source).byte_offset(source, position)?;
    let dotted = dotted_name_before(source, offset)?;
    let mut programs = vec![scope.program.clone()];
    if let Some(path) = file_uri_to_path(uri) {
        programs.extend(sibling_programs(&path, overlays, scope.analysis.as_deref()));
    }
    let (first, fields) = dotted.segments.split_first()?;
    if fields.is_empty()
        && let Some(variants) = enum_variants(&programs, first)
    {
        return Some(variants);
    }
    let mut type_name = binding_type(scope, offset, first)?;
    for field in fields {
        type_name = field_type(&programs, &type_name, field)?;
    }
    let chain = dotted.segments.join(".");
    let replaced = replacement(source, dotted.start, offset);
    let mut items = field_items(&programs, &type_name);
    items.extend(verb_items(&programs, &type_name, &chain, &replaced));
    Some(items)
}

/// The dotted name that ends right before the dot the cursor follows, with
/// the member being written after the dot skipped.
fn dotted_name_before(source: &str, offset: usize) -> Option<DottedName<'_>> {
    let before = source.get(..offset)?;
    let head = before.trim_end_matches(is_name_character).strip_suffix('.')?;
    let start = head.trim_end_matches(|character| is_name_character(character) || character == '.');
    let name = &head[start.len()..];
    let segments: Vec<&str> = name.split('.').collect();
    segments
        .iter()
        .all(|segment| segment.chars().next().is_some_and(|first| !first.is_ascii_digit()))
        .then_some(DottedName { segments, start: start.len() })
}

fn is_name_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// The range from the start of the dotted name to the cursor, as a range of
/// the text the client holds.
fn replacement(source: &str, start: usize, offset: usize) -> Value {
    let index = LineIndex::new(source);
    json!({"start": index.position(source, start), "end": index.position(source, offset)})
}

fn enum_variants(programs: &[Program], name: &str) -> Option<Vec<Value>> {
    programs.iter().flat_map(|program| &program.declarations).find_map(|declaration| {
        let TopLevelDecl::Enum(definition) = declaration else { return None };
        (definition.name == name).then(|| {
            definition
                .variants
                .iter()
                .map(|variant| {
                    let payload = match variant.payload {
                        EnumPayload::Unit => "",
                        EnumPayload::Tuple(_) | EnumPayload::Struct(_) => " with a payload",
                    };
                    json!({
                        "label": variant.name,
                        "kind": 20,
                        "detail": format!("variant of {name}{payload}"),
                        "data": {"kind": "enum-variant", "enum": name, "symbol": variant.name},
                    })
                })
                .collect()
        })
    })
}

/// The type name, without arguments, of the binding `name` the cursor sees:
/// its declared type in the verb around the cursor, or the type the package
/// analysis recorded for it.
fn binding_type(scope: &CompletionScope, offset: usize, name: &str) -> Option<String> {
    let declared = scope.enclosing_verb(offset).and_then(|verb| {
        let parameter = verb.params.iter().find(|param| param.name == name);
        parameter.map(|param| param.ty.name.clone()).or_else(|| {
            verb.body.statements.iter().find_map(|statement| match statement {
                Stmt::OwnerDecl { name: declared, ty, resolved_type, .. } if declared == name => {
                    resolved_type.as_ref().map(|ty| ty.name.clone()).or_else(|| ty.clone())
                }
                _ => None,
            })
        })
    });
    let recorded = || {
        let facts = &scope.analysis.as_ref()?.opened_file_facts()?.facts;
        facts
            .bindings
            .iter()
            .rev()
            .find(|binding| binding.name == name)
            .map(|binding| binding.type_name.clone())
    };
    let type_name = declared.or_else(recorded)?;
    let base = type_name.split('[').next().unwrap_or(&type_name).trim();
    (!base.is_empty() && base != "inferred").then(|| base.to_owned())
}

fn field_type(programs: &[Program], struct_name: &str, field: &str) -> Option<String> {
    programs.iter().flat_map(|program| &program.declarations).find_map(|declaration| {
        let TopLevelDecl::Struct(definition) = declaration else { return None };
        if definition.name != struct_name {
            return None;
        }
        definition
            .fields
            .iter()
            .find(|candidate| candidate.name == field)
            .map(|candidate| candidate.ty.name.clone())
    })
}

fn field_items(programs: &[Program], struct_name: &str) -> Vec<Value> {
    programs
        .iter()
        .flat_map(|program| &program.declarations)
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Struct(definition) if definition.name == struct_name => Some(definition),
            _ => None,
        })
        .flat_map(|definition| {
            definition.fields.iter().map(move |field| {
                json!({
                    "label": field.name,
                    "kind": 5,
                    "detail": format!("field of {}: {}", definition.name, field.ty.canonical_key()),
                    "data": {"kind": "struct-field", "struct": definition.name, "symbol": field.name},
                })
            })
        })
        .collect()
}

/// The verbs whose first parameter is `self` of the type `type_name`, each as
/// the call that accepting it writes in place of `chain.`.
fn verb_items(programs: &[Program], type_name: &str, chain: &str, range: &Value) -> Vec<Value> {
    programs
        .iter()
        .flat_map(|program| &program.declarations)
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) => Some(verb),
            _ => None,
        })
        .filter_map(|verb| {
            let receiver = verb.params.first().filter(|param| param.name == "self")?;
            (receiver.ty.name == type_name).then(|| {
                let call = format!("{}(self: {} {chain}, )", verb.name, role_name(&receiver.role));
                json!({
                    "label": verb.name,
                    "kind": 3,
                    "detail": call,
                    "filterText": format!("{chain}.{}", verb.name),
                    "textEdit": {"range": range, "newText": call},
                    "data": {"kind": "receiver-verb", "symbol": verb.name},
                })
            })
        })
        .collect()
}
