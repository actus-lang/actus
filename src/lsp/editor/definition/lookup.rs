use std::path::Path;

use crate::ast::{Block, Param, Program, Stmt, TopLevelDecl};
use crate::lexer::{SourceSpan, Token, TokenKind, scan};
use crate::parser::parse;
use crate::project::check::OpenSources;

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
/// candidates, so rename and references leave an ambiguous name alone (REQ-DIAG-0019).
pub fn find_definition(
    uri: &str,
    source: &str,
    position: &LspPosition,
    overlays: &OpenSources,
) -> Option<DefinitionLocation> {
    let mut found =
        resolve_definitions(uri, source, position, overlays, &PackageKnowledge::default());
    // A name that several declarations answer has no one definition to rename or to
    // count references of.
    (found.len() == 1).then(|| found.remove(0))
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
    resolve_definitions(uri, source, position, &store.source_overlays(), &knowledge)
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
    let entry = index.entry(index.use_at(path, offset)?)?;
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

/// The order of the search: a place the identity index names, a parameter or local
/// binding in scope, then a declaration of the same file, then of a sibling file,
/// then an import.
fn resolve_definitions(
    uri: &str,
    source: &str,
    position: &LspPosition,
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
) -> Vec<DefinitionLocation> {
    let tokens = scan(source).0;
    let Some(offset) = LineIndex::new(source).byte_offset(source, position) else {
        return Vec::new();
    };
    let Some(current_path) = file_uri_to_path(uri) else { return Vec::new() };
    if let Some(found) = indexed_definition(knowledge, &current_path, offset, overlays) {
        return vec![found];
    }
    let Some((qualified_name, name)) = qualified_identifier_at(source, &tokens, offset) else {
        return Vec::new();
    };
    let parsed = parse(tokens.clone()).ok();
    let Some(program) = parsed.as_ref().or(knowledge.last_valid.as_ref()) else {
        return Vec::new();
    };
    let local =
        declared_in_file(source, &tokens, program, parsed.is_some(), &qualified_name, offset);
    if let Some(span) = local {
        let documentation =
            crate::lsp::editor::hover::contract_documentation_for_name(program, &name);
        return vec![location(uri, source, span, documentation)];
    }
    if qualified_name == name
        && let Some(site) = crate::lsp::editor::sibling_declarations::declaration_site(
            &current_path,
            &name,
            overlays,
            knowledge.analysis.as_deref(),
        )
    {
        let documentation = parse(scan(&site.source).0).ok().and_then(|sibling| {
            crate::lsp::editor::hover::contract_documentation_for_name(&sibling, &name)
        });
        return vec![location(
            &path_to_file_uri(&site.path),
            &site.source,
            site.span,
            documentation,
        )];
    }
    super::imports::imported_definitions(&current_path, program, &qualified_name, overlays)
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

/// The declaration of `name` that a use at `use_offset` sees. A top-level
/// declaration is visible in the whole file, so it is found wherever it is
/// written; a parameter or a local binding is visible after its declaration
/// only, and the nearest declaration before the use wins over a top-level one.
fn local_definition(
    source: &str,
    program: &Program,
    name: &str,
    use_offset: usize,
) -> Option<SourceSpan> {
    let mut top_level = Vec::new();
    let mut scoped = Vec::new();
    for declaration in &program.declarations {
        collect_top_level_definition(source, declaration, name, &mut top_level);
        collect_generic_parameter_definitions(source, declaration, name, &mut scoped);
        if let TopLevelDecl::Struct(definition) = declaration {
            collect_struct_field_definitions(source, definition, name, &mut scoped);
        }
        if let TopLevelDecl::Pack(pack) = declaration {
            collect_pack_field_definitions(source, pack, name, &mut scoped);
        }
        if let TopLevelDecl::Verb(verb) = declaration
            && verb.span.start <= use_offset
            && use_offset <= verb.span.end
        {
            collect_params(source, &verb.params, name, &mut scoped);
            collect_block_definitions(source, &verb.body, name, &mut scoped);
        }
    }
    let before_use = scoped
        .iter()
        .chain(top_level.iter())
        .filter(|span| span.start <= use_offset)
        .max_by_key(|span| span.start)
        .copied();
    before_use.or_else(|| top_level.into_iter().min_by_key(|span| span.start))
}

fn collect_generic_parameter_definitions(
    source: &str,
    declaration: &TopLevelDecl,
    name: &str,
    definitions: &mut Vec<SourceSpan>,
) {
    let parameters = match declaration {
        TopLevelDecl::Verb(value) => &value.generic_parameters,
        TopLevelDecl::ExternalVerb(value) => &value.generic_parameters,
        TopLevelDecl::Struct(value) => &value.generic_parameters,
        TopLevelDecl::Enum(value) => &value.generic_parameters,
        _ => return,
    };
    for parameter in parameters {
        if parameter.name == name
            && let Some(identifier) = identifier_span(source, parameter.span, name)
        {
            definitions.push(identifier);
        }
    }
}

fn collect_struct_field_definitions(
    source: &str,
    definition: &crate::ast::StructDef,
    name: &str,
    definitions: &mut Vec<SourceSpan>,
) {
    for field in &definition.fields {
        if field.name == name
            && let Some(identifier) = identifier_span(source, field.span, name)
        {
            definitions.push(identifier);
        }
    }
}

fn collect_pack_field_definitions(
    source: &str,
    pack: &crate::ast::PackDecl,
    name: &str,
    definitions: &mut Vec<SourceSpan>,
) {
    if pack.storage_name == name
        && let Some(span) = pack_storage_definition_span(source, pack)
    {
        definitions.push(span);
    }
    for field in &pack.fields {
        if field.name == name
            && let Some(identifier) = identifier_span(source, field.span, name)
        {
            definitions.push(identifier);
        }
    }
}

fn pack_storage_definition_span(source: &str, pack: &crate::ast::PackDecl) -> Option<SourceSpan> {
    let start = pack.span.start.min(source.len());
    let end = pack.span.end.min(source.len()).max(start);
    let tokens = scan(&source[start..end]).0;
    tokens.windows(2).find_map(|window| {
        if !matches!(window[0].kind, TokenKind::Erg) {
            return None;
        }
        let TokenKind::Identifier(name) = &window[1].kind else { return None };
        (name == &pack.storage_name)
            .then_some(SourceSpan::new(start + window[1].span.start, start + window[1].span.end))
    })
}

fn collect_top_level_definition(
    source: &str,
    declaration: &TopLevelDecl,
    name: &str,
    definitions: &mut Vec<SourceSpan>,
) {
    if top_level_name(declaration) == Some(name)
        && let Some(identifier) = identifier_span(source, top_level_extent(declaration), name)
    {
        definitions.push(identifier);
    }
}

/// The name a top-level declaration introduces into the scope of the file.
fn top_level_name(declaration: &TopLevelDecl) -> Option<&str> {
    match declaration {
        TopLevelDecl::Verb(value) => Some(&value.name),
        TopLevelDecl::ExternalVerb(value) => Some(&value.name),
        TopLevelDecl::Struct(value) => Some(&value.name),
        TopLevelDecl::Enum(value) => Some(&value.name),
        TopLevelDecl::Role(value) => Some(&value.name),
        TopLevelDecl::Pack(value) => Some(&value.name),
        TopLevelDecl::Constant(value) => Some(&value.name),
        _ => None,
    }
}

fn top_level_extent(declaration: &TopLevelDecl) -> SourceSpan {
    match declaration {
        TopLevelDecl::Verb(value) => value.span,
        TopLevelDecl::ExternalVerb(value) => value.span,
        TopLevelDecl::Struct(value) => value.span,
        TopLevelDecl::Enum(value) => value.span,
        TopLevelDecl::Role(value) => value.span,
        TopLevelDecl::Pack(value) => value.span,
        TopLevelDecl::Constant(value) => value.span,
        _ => SourceSpan::new(0, 0),
    }
}

fn collect_params(source: &str, params: &[Param], name: &str, definitions: &mut Vec<SourceSpan>) {
    for parameter in params {
        if parameter.name == name
            && let Some(identifier) = identifier_span(source, parameter.span, name)
        {
            definitions.push(identifier);
        }
    }
}

fn collect_block_definitions(
    source: &str,
    block: &Block,
    name: &str,
    definitions: &mut Vec<SourceSpan>,
) {
    for statement in &block.statements {
        match statement {
            Stmt::OwnerDecl { name: declared, span, .. } if declared == name => {
                if let Some(identifier) = identifier_span(source, *span, name) {
                    definitions.push(identifier);
                }
            }
            Stmt::Loop(nested) | Stmt::Block(nested) => {
                collect_block_definitions(source, nested, name, definitions)
            }
            Stmt::ForRange { binding, body, .. } => {
                if binding.name == name
                    && let Some(identifier) = identifier_span(source, binding.span, name)
                {
                    definitions.push(identifier);
                }
                collect_block_definitions(source, body, name, definitions);
            }
            Stmt::ForArray { binding, body, .. } => {
                if binding.name == name
                    && let Some(identifier) = identifier_span(source, binding.span, name)
                {
                    definitions.push(identifier);
                }
                collect_block_definitions(source, body, name, definitions);
            }
            Stmt::If { then_branch, else_branch, .. } => {
                collect_block_definitions(source, then_branch, name, definitions);
                if let Some(crate::ast::IfBranch::Block(block)) = else_branch {
                    collect_block_definitions(source, block, name, definitions);
                }
            }
            _ => {}
        }
    }
}

pub(in crate::lsp::editor) fn top_level_span(
    source: &str,
    program: &Program,
    name: &str,
) -> Option<SourceSpan> {
    program.declarations.iter().find_map(|declaration| {
        (top_level_name(declaration) == Some(name))
            .then(|| identifier_span(source, top_level_extent(declaration), name))
            .flatten()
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

pub(in crate::lsp::editor) fn identifier_span(
    source: &str,
    span: SourceSpan,
    name: &str,
) -> Option<SourceSpan> {
    let (tokens, _) = scan(source.get(span.start..span.end)?);
    tokens.into_iter().find_map(|token| match token.kind {
        TokenKind::Identifier(identifier) if identifier == name => {
            Some(SourceSpan::new(span.start + token.span.start, span.start + token.span.end))
        }
        _ => None,
    })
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
