//! The declarations that a file writes itself, found by their written name.

use crate::ast::{Block, Param, Program, Stmt, TopLevelDecl};
use crate::lexer::{SourceSpan, TokenKind, scan};

use super::written_names::identifier_span;

/// The declaration of `name` that a use at `use_offset` sees. A top-level
/// declaration is visible in the whole file, so it is found wherever it is
/// written; a parameter or a local binding is visible after its declaration
/// only, and the nearest declaration before the use wins over a top-level one.
pub(super) fn local_definition(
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
pub(super) fn top_level_name(declaration: &TopLevelDecl) -> Option<&str> {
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
