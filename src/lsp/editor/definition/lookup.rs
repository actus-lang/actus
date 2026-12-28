use std::path::{Path, PathBuf};

use crate::ast::Program;
use crate::lexer::{SourceSpan, Token, TokenKind, scan};
use crate::parser::parse;
use crate::project::check::OpenSources;

use super::file_declarations::{local_definition, top_level_name};
use super::method_sites::{
    MethodSite, ParsedText, calls_performer, method_declared_at, possible_methods,
};
use crate::lsp::editor::declaration_index::{DeclarationEntry, DeclarationIndex, NamedDeclaration};
use crate::lsp::editor::documents::DocumentStore;
use crate::lsp::editor::package::PackageAnalysis;
use crate::lsp::editor::position::{LineIndex, LspPosition, LspRange};
use crate::lsp::editor::query_cache::ParseSnapshot;
use crate::lsp::editor::uri::{file_uri_to_path, path_to_file_uri};
use crate::target::TargetSpec;

#[derive(Clone, Debug)]
pub struct DefinitionLocation {
    pub uri: String,
    pub range: LspRange,
    pub documentation: Option<String>,
}

/// The one definition of the name at `position`; none when the name has several
/// candidates (REQ-DIAG-0019).
pub(in crate::lsp) fn find_definition(
    uri: &str,
    source: &str,
    position: &LspPosition,
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
) -> Option<DefinitionLocation> {
    let mut found = find_definitions(uri, source, position, overlays, knowledge);
    (found.len() == 1).then(|| found.remove(0))
}

/// Every definition that the name at `position` can have.
pub(in crate::lsp) fn find_definitions(
    uri: &str,
    source: &str,
    position: &LspPosition,
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
) -> Vec<DefinitionLocation> {
    resolve_definitions(uri, source, position, overlays, knowledge).locations
}

/// What a name stands for in a rename and among the references of a declaration.
pub(in crate::lsp) enum NamedPlace {
    /// The declaration that the analysis recorded for the name, or the only one that it can have.
    /// A method is one action, whoever performs it, so it stands as its role declares it.
    One {
        declaration: DefinitionLocation,
        /// The files that declare it: that of the role and those of its performances for a method.
        declared_in: Vec<PathBuf>,
    },
    /// The name has no record, and each of these declarations can be the one that it names.
    Unrecorded(Vec<DefinitionLocation>),
}

/// What the name at `position` stands for; `None` for a name that nothing declares. Where the
/// analysis recorded a use, the record alone answers.
///
/// REQ-DIAG-0036, REQ-DIAG-0037
pub(in crate::lsp) fn find_named(
    uri: &str,
    source: &str,
    position: &LspPosition,
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
) -> Option<NamedPlace> {
    if let Some(recorded) = recorded_use(uri, source, position, knowledge) {
        return recorded_name(uri, source, &recorded, overlays);
    }
    let Definitions { mut locations, can_be_method } =
        resolve_definitions(uri, source, position, overlays, knowledge);
    match locations.len() {
        0 => None,
        1 if !can_be_method => {
            let declaration = locations.remove(0);
            Some(NamedPlace::One { declaration, declared_in: Vec::new() })
        }
        _ => Some(NamedPlace::Unrecorded(locations)),
    }
}

/// A place of a file that the index of the current analysis has a use for.
struct RecordedUse<'a> {
    index: &'a DeclarationIndex,
    path: PathBuf,
    offset: usize,
    named: &'a NamedDeclaration,
}

fn recorded_use<'a>(
    uri: &str,
    source: &str,
    position: &LspPosition,
    knowledge: &'a PackageKnowledge,
) -> Option<RecordedUse<'a>> {
    let index = knowledge.current.as_ref()?.declarations()?;
    let path = file_uri_to_path(uri)?;
    let offset = LineIndex::new(source).byte_offset(source, position)?;
    let named = index.use_at(&path, offset)?;
    Some(RecordedUse { index, path, offset, named })
}

/// The declaration that is named by the word at the place `recorded`. In `left::Header` only
/// `Header` is the name of the declaration: `left` is a module, `Self` is no name of a type, and a
/// variant has a name of its own, so a rename of the declaration leaves them.
///
/// REQ-DIAG-0018, REQ-DIAG-0036
fn recorded_name(
    uri: &str,
    source: &str,
    recorded: &RecordedUse<'_>,
    overlays: &OpenSources,
) -> Option<NamedPlace> {
    let RecordedUse { index, path, offset, named } = recorded;
    let mut entry = index.entry(named)?;
    if identifier_at(&scan(source).0, *offset)? != entry.name {
        return None;
    }
    let mut declared_in = Vec::new();
    if let Some(method) = named.method() {
        let in_role = NamedDeclaration::RoleMethod(method.clone());
        entry = index.entry(&in_role).unwrap_or(entry);
        declared_in = index.declarations_of(method).map(|entry| entry.path.clone()).collect();
    }
    let declaration = if entry.path == *path {
        location(uri, source, entry.name_span, None)
    } else {
        entry_location(entry, overlays)?
    };
    Some(NamedPlace::One { declaration, declared_in })
}

/// What the language server knows about the package of a document besides its
/// current text: the analysis that checks the package, and the program the
/// document last parsed to, for the time the current text does not parse.
#[derive(Default)]
pub(in crate::lsp) struct PackageKnowledge {
    pub(in crate::lsp) analysis: Option<std::sync::Arc<PackageAnalysis>>,
    pub(in crate::lsp) last_valid: Option<Program>,
    /// The analysis of the current text of the document, when the package checks:
    /// the only one whose index has the places of the text as the client sees them.
    pub(in crate::lsp) current: Option<std::sync::Arc<PackageAnalysis>>,
}

impl PackageKnowledge {
    /// The knowledge of the open document `uri` of `store` that holds for its text as it is now:
    /// a rename and the references read no place of an older text.
    pub(in crate::lsp) fn of_text(store: &DocumentStore, uri: &str, target: &TargetSpec) -> Self {
        let current = Self::of_document(store, uri, target).current;
        Self { analysis: current.clone(), last_valid: None, current }
    }

    /// The knowledge of the open document `uri` of `store`.
    pub(in crate::lsp) fn of_document(
        store: &DocumentStore,
        uri: &str,
        target: &TargetSpec,
    ) -> Self {
        match store.parse_snapshot(uri) {
            Some(ParseSnapshot::Valid(program)) => {
                let current = store.package_analysis(uri, target, &program).filter(|a| a.checks());
                Self {
                    analysis: current.clone().or_else(|| store.last_checked_package(uri)),
                    last_valid: None,
                    current,
                }
            }
            _ => Self {
                analysis: store.last_checked_package(uri),
                last_valid: store.last_valid_program(uri),
                current: None,
            },
        }
    }
}

/// The definitions of the name at `position` in the open document `uri`, with
/// the facts of its package: the declarations of the sibling files of its
/// directory module come from the analysis `actus check` runs (BUG-0184). A name
/// that two opened modules offer has both definitions (REQ-DIAG-0019).
pub(in crate::lsp) fn find_definitions_in_workspace(
    uri: &str,
    source: &str,
    position: &LspPosition,
    store: &DocumentStore,
    target: &TargetSpec,
) -> Vec<DefinitionLocation> {
    let knowledge = PackageKnowledge::of_document(store, uri, target);
    find_definitions(uri, source, position, &store.source_overlays(), &knowledge)
}

/// The declaration that the identity index of the current analysis names at
/// `offset`, with the location of its name (REQ-DIAG-0018). A declaration is
/// shown with the documentation of a verb only, as it was before the index.
fn indexed_definition(
    knowledge: &PackageKnowledge,
    path: &Path,
    offset: usize,
    overlays: &OpenSources,
) -> Option<DefinitionLocation> {
    let index = knowledge.current.as_ref()?.declarations()?;
    entry_location(index.entry(index.use_at(path, offset)?)?, overlays)
}

fn entry_location(entry: &DeclarationEntry, overlays: &OpenSources) -> Option<DefinitionLocation> {
    let source = crate::lsp::editor::module_scope::source_for_path(&entry.path, overlays)?;
    let documentation = entry.kind.is_verb().then(|| entry.documentation.clone()).flatten();
    Some(location(&path_to_file_uri(&entry.path), &source, entry.name_span, documentation))
}

/// The declaration of `qualified_name` that the file itself holds: none for a name
/// written after a module, which is that module's declaration and never a declaration
/// of the file with the same name (REQ-DIAG-0019). `current` says whether `program`
/// is the program of the text, whose spans are the text's own.
fn declared_in_file(
    source: &str,
    tokens: &[Token],
    program: &Program,
    current: bool,
    qualified_name: &str,
    offset: usize,
) -> Option<SourceSpan> {
    let (namespace, name) = qualified_name.rsplit_once("::").unzip();
    let name = name.unwrap_or(qualified_name);
    if namespace.is_some_and(|namespace| super::imports::is_import_binding(program, namespace)) {
        return None;
    }
    if current {
        local_definition(source, program, name, offset)
    } else {
        relocated_definition(tokens, program, name)
    }
}

/// The definitions that a name can have.
#[derive(Default)]
struct Definitions {
    locations: Vec<DefinitionLocation>,
    /// Whether no record says what the name is, and it can be the method of a role.
    can_be_method: bool,
}

/// The order of the search: a place the identity index names, a parameter or local
/// binding in scope, then a declaration of the same file, then of a sibling file,
/// then an import. A call that writes `self` and has no record can name a method too:
/// each method of that name is a definition beside the verb (REQ-DIAG-0037).
fn resolve_definitions(
    uri: &str,
    source: &str,
    position: &LspPosition,
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
) -> Definitions {
    let tokens = scan(source).0;
    let Some(offset) = LineIndex::new(source).byte_offset(source, position) else {
        return Definitions::default();
    };
    let Some(path) = file_uri_to_path(uri) else { return Definitions::default() };
    if let Some(found) = indexed_definition(knowledge, &path, offset, overlays) {
        return Definitions { locations: vec![found], can_be_method: false };
    }
    let Some((qualified_name, name)) = qualified_identifier_at(source, &tokens, offset) else {
        return Definitions::default();
    };
    let parsed = parse(tokens.clone()).ok();
    let Some(program) = parsed.as_ref().or(knowledge.last_valid.as_ref()) else {
        return Definitions::default();
    };
    let written = WrittenPlace { tokens: &tokens, qualified_name: &qualified_name, name: &name };
    let text = ParsedText { path: &path, uri, source, program };
    if parsed.is_some()
        && let Some(method) = method_declared_at(&text, offset)
    {
        return Definitions { locations: vec![method.location()], can_be_method: true };
    }
    let mut locations =
        written_definitions(&text, &written, offset, parsed.is_some(), (overlays, knowledge));
    let mut can_be_method = false;
    if qualified_name == name && calls_performer(&tokens, offset) {
        let methods = match parsed {
            Some(_) => possible_methods(&text, &name, overlays, knowledge.analysis.as_deref())
                .iter()
                .map(MethodSite::location)
                .collect(),
            None => relocated_verbs(uri, source, &tokens, &name),
        };
        for method in methods {
            if !locations.iter().any(|one| one.uri == method.uri && one.range == method.range) {
                locations.push(method);
                can_be_method = true;
            }
        }
    }
    Definitions { locations, can_be_method }
}

/// Every place of the text that declares a verb or a method `name`, for a text that does not parse:
/// the words around the name do not say there which of the two it is.
fn relocated_verbs(
    uri: &str,
    source: &str,
    tokens: &[Token],
    name: &str,
) -> Vec<DefinitionLocation> {
    let declared = tokens.windows(2).filter(|pair| {
        matches!(pair[0].kind, TokenKind::Verb)
            && matches!(&pair[1].kind, TokenKind::Identifier(found) if found == name)
    });
    declared.map(|pair| location(uri, source, pair[1].span, None)).collect()
}

/// A name as the text writes it.
struct WrittenPlace<'a> {
    tokens: &'a [Token],
    qualified_name: &'a str,
    name: &'a str,
}

/// The definitions that the declarations of the file, of its siblings and of the modules that it
/// imports give the name. `current` says whether the program of `text` is that of its source.
fn written_definitions(
    text: &ParsedText<'_>,
    written: &WrittenPlace<'_>,
    offset: usize,
    current: bool,
    (overlays, knowledge): (&OpenSources, &PackageKnowledge),
) -> Vec<DefinitionLocation> {
    let ParsedText { path: current_path, uri, source, program } = *text;
    let WrittenPlace { tokens, qualified_name, name } = *written;
    let local = declared_in_file(source, tokens, program, current, qualified_name, offset);
    if let Some(span) = local {
        let documentation =
            crate::lsp::editor::hover::contract_documentation_for_name(program, name);
        return vec![location(uri, source, span, documentation)];
    }
    if qualified_name == name
        && let Some(site) = crate::lsp::editor::sibling_declarations::declaration_site(
            current_path,
            name,
            overlays,
            knowledge.analysis.as_deref(),
        )
    {
        let documentation = parse(scan(&site.source).0).ok().and_then(|sibling| {
            crate::lsp::editor::hover::contract_documentation_for_name(&sibling, name)
        });
        return vec![location(
            &path_to_file_uri(&site.path),
            &site.source,
            site.span,
            documentation,
        )];
    }
    super::imports::imported_definitions(current_path, program, qualified_name, overlays)
}

/// The top-level declaration `name` of the program the document last parsed
/// to, found again in the current text by its keyword and name; `None` when
/// the declaration is not where it can be told (a position of the old text is
/// never used, so the jump cannot land on a wrong place).
fn relocated_definition(tokens: &[Token], program: &Program, name: &str) -> Option<SourceSpan> {
    program.declarations.iter().find(|declaration| top_level_name(declaration) == Some(name))?;
    tokens.windows(2).find_map(|pair| {
        let declares = matches!(
            pair[0].kind,
            TokenKind::Verb
                | TokenKind::Struct
                | TokenKind::Pack
                | TokenKind::Serialize
                | TokenKind::Enum
                | TokenKind::Role
                | TokenKind::Const
        );
        (declares && matches!(&pair[1].kind, TokenKind::Identifier(found) if found == name))
            .then_some(pair[1].span)
    })
}

fn identifier_at(tokens: &[Token], offset: usize) -> Option<String> {
    tokens.iter().find_map(|token| {
        if token.span.start <= offset
            && offset <= token.span.end
            && let TokenKind::Identifier(name) = &token.kind
        {
            return Some(name.clone());
        }
        None
    })
}

fn qualified_identifier_at(
    source: &str,
    tokens: &[Token],
    offset: usize,
) -> Option<(String, String)> {
    let name = identifier_at(tokens, offset)?;
    let token_index = tokens.iter().position(|token| {
        token.span.start <= offset
            && offset <= token.span.end
            && matches!(&token.kind, TokenKind::Identifier(value) if value == &name)
    })?;
    let mut start = token_index;
    while start >= 2
        && matches!(tokens[start - 1].kind, TokenKind::ColonColon)
        && matches!(tokens[start - 2].kind, TokenKind::Identifier(_))
    {
        start -= 2;
    }
    let path = &source[tokens[start].span.start..tokens[token_index].span.end];
    Some((path.to_owned(), name))
}

pub(super) fn location(
    uri: &str,
    source: &str,
    span: SourceSpan,
    documentation: Option<String>,
) -> DefinitionLocation {
    let index = LineIndex::new(source);
    DefinitionLocation {
        uri: uri.to_owned(),
        range: LspRange {
            start: index.position(source, span.start),
            end: index.position(source, span.end),
        },
        documentation,
    }
}
