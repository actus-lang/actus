//! Completion after a dot: what a name written before `.` offers.
//!
//! `Mode.` offers the variants of the enum `Mode`. `x.` offers the fields of
//! the struct that `x` is, and the verbs whose `self` parameter takes the type
//! of `x`, written in the one call form of ADR-0134, `verb(self: ROLE x, )`,
//! with the role the verb's signature declares; accepting one replaces the
//! text from `x` to the cursor (BUG-0184). Role methods of a `perform` are not
//! offered yet.

use serde_json::{Value, json};

use super::items::role_name;
use super::scope::CompletionScope;
use crate::ast::{EnumPayload, Program, Stmt, TopLevelDecl, TypeName};
use crate::lsp::editor::position::{LineIndex, LspPosition};
use crate::lsp::editor::sibling_declarations::sibling_programs;
use crate::lsp::editor::uri::file_uri_to_path;
use crate::project::check::OpenSources;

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
    overlays: &OpenSources,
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
    let written = binding_type(scope, offset, first)?;
    let receiver = Receiver::of(uri, &written, &programs, scope, overlays);
    let (lookup, mut type_name) = match &receiver.programs {
        Some(imported) => (imported, receiver.bare.clone()),
        None => (&programs, written.clone()),
    };
    for field in fields {
        type_name = field_type(lookup, &type_name, field)?;
    }
    let call = Call {
        chain: dotted.segments.join("."),
        replaced: replacement(source, dotted.start, offset),
    };
    let own_name = if fields.is_empty() { written } else { type_name.clone() };
    let found = Found { receiver, own_name, type_name, direct: fields.is_empty() };
    Some(receiver_items(&programs, &found, &call))
}

/// The struct that the receiver of a member is, as the document and as the
/// declaring programs name it.
struct Found {
    receiver: Receiver,
    /// The type as the document writes it.
    own_name: String,
    /// The struct name, after the fields written after the receiver.
    type_name: String,
    /// Whether no field is written between the receiver and the dot.
    direct: bool,
}

/// The fields of the struct and the verbs that take it as `self`.
fn receiver_items(programs: &[Program], found: &Found, call: &Call) -> Vec<Value> {
    let lookup = found.receiver.programs.as_deref().unwrap_or(programs);
    let shown = match (&found.receiver.qualifier, found.direct) {
        (Some(qualifier), true) => format!("{qualifier}::{}", found.type_name),
        _ => found.type_name.clone(),
    };
    let mut items = field_items(lookup, &found.type_name, &shown);
    items.extend(verb_items(programs, &found.own_name, call, ""));
    if found.receiver.programs.is_some() && found.direct {
        let prefix = found.receiver.qualifier.as_ref().map(|qualifier| format!("{qualifier}::"));
        items.extend(verb_items(lookup, &found.type_name, call, &prefix.unwrap_or_default()));
    }
    items
}

/// The text a receiver verb replaces: the dotted name and its range.
struct Call {
    chain: String,
    replaced: Value,
}

/// The struct a receiver has: its name without the module it is written after, and
/// the programs that declare it when they are not those of the document and its
/// sibling files (REQ-DIAG-0022).
struct Receiver {
    qualifier: Option<String>,
    bare: String,
    programs: Option<Vec<Program>>,
}

impl Receiver {
    /// A type written after a module (`left::Header`) is the struct of that
    /// module's exports. A type written alone is the struct of the document and its
    /// siblings; when none of them declares it, it is the struct that an `open`
    /// import exports. REQ-DIAG-0022
    fn of(
        uri: &str,
        written: &str,
        own: &[Program],
        scope: &CompletionScope,
        overlays: &OpenSources,
    ) -> Self {
        let (qualifier, bare) = match written.rsplit_once("::") {
            Some((qualifier, bare)) => (Some(qualifier.to_owned()), bare.to_owned()),
            None => (None, written.to_owned()),
        };
        let declared = |programs: &[Program]| {
            programs.iter().flat_map(|program| &program.declarations).any(
                |declaration| matches!(declaration, TopLevelDecl::Struct(found) if found.name == bare),
            )
        };
        if qualifier.is_none() && declared(own) {
            return Self { qualifier, bare, programs: None };
        }
        let imported = super::imported_programs::exporting_programs(
            uri,
            &scope.program,
            qualifier.as_deref(),
            &bare,
            overlays,
        );
        match (imported.is_empty(), qualifier) {
            (true, _) => Self { qualifier: None, bare: written.to_owned(), programs: None },
            (false, qualifier) => Self { qualifier, bare, programs: Some(imported) },
        }
    }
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
        parameter.map(|param| place_type(&param.ty)).or_else(|| {
            verb.body.statements.iter().find_map(|statement| match statement {
                Stmt::OwnerDecl { name: declared, ty, resolved_type, .. } if declared == name => {
                    resolved_type.as_ref().map(place_type).or_else(|| ty.clone())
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
            .map(|binding| binding.place_type.clone())
    };
    let type_name = declared.or_else(recorded)?;
    let base = type_name.split('[').next().unwrap_or(&type_name).trim();
    (!base.is_empty() && base != "inferred").then(|| base.to_owned())
}

/// The name of the type whose members a place of `type_name` offers: a box
/// offers those of its contents (REQ-STD-0020).
fn place_type(type_name: &TypeName) -> String {
    type_name.boxed_contents().unwrap_or(type_name).name.clone()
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
            .map(|candidate| place_type(&candidate.ty))
    })
}

fn field_items(programs: &[Program], struct_name: &str, shown: &str) -> Vec<Value> {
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
                    "detail": format!("field of {shown}: {}", field.ty.canonical_key()),
                    "data": {"kind": "struct-field", "struct": definition.name, "symbol": field.name},
                })
            })
        })
        .collect()
}

/// The verbs whose first parameter is `self` of the type `type_name`, each as
/// the call that accepting it writes in place of `chain.`.
fn verb_items(programs: &[Program], type_name: &str, call: &Call, prefix: &str) -> Vec<Value> {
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
                let text = format!(
                    "{prefix}{}(self: {} {}, )",
                    verb.name,
                    role_name(&receiver.role),
                    call.chain
                );
                json!({
                    "label": verb.name,
                    "kind": 3,
                    "detail": text,
                    "filterText": format!("{}.{}", call.chain, verb.name),
                    "textEdit": {"range": call.replaced, "newText": text},
                    "data": {"kind": "receiver-verb", "symbol": verb.name},
                })
            })
        })
        .collect()
}
