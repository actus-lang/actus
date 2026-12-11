use std::path::Path;

use crate::lexer::{SourceSpan, Token, TokenKind, scan};
use crate::lsp::editor::declaration_index::DeclarationKind;
use crate::lsp::editor::package_analysis::PackageAnalysis;
use crate::target::TargetSpec;

/// The token types of a type and of a verb that the language performs.
const TYPE: u32 = 0;
const INTRINSIC: u32 = 11;

/// The tokens of `source`, the text of a document. `library` is the analysis of its package and
/// its path, when the package checks: it tells which names are declarations of the standard
/// library.
pub(super) fn full(
    source: &str,
    target: &TargetSpec,
    library: Option<(&PackageAnalysis, &Path)>,
) -> serde_json::Value {
    let tokens = scan(source).0;
    let uses = library.map(|(analysis, path)| library_uses(analysis, path)).unwrap_or_default();
    let inactive = inactive_spans(source, target);
    let index = crate::lsp::workspace::position::LineIndex::new(source);
    let mut previous_line = 0;
    let mut previous_start = 0;
    let mut data = Vec::new();
    for (token_index, token) in tokens.iter().enumerate() {
        let library_type = || library_token_type(token, &uses);
        let Some(token_type) = token_type(&tokens, token_index).or_else(library_type) else {
            continue;
        };
        let start = index.position(source, token.span.start);
        let end = index.position(source, token.span.end);
        let delta_line = start.line - previous_line;
        let delta_start =
            if delta_line == 0 { start.character - previous_start } else { start.character };
        let modifier = u32::from(
            inactive
                .iter()
                .any(|span| span.start <= token.span.start && token.span.end <= span.end),
        );
        data.extend([
            delta_line,
            delta_start,
            end.character - start.character,
            token_type,
            modifier,
        ]);
        previous_line = start.line;
        previous_start = start.character;
    }
    serde_json::json!({"data": data})
}

/// A place that names a declaration of the standard library, its name, and its token type.
type LibraryUse<'a> = (SourceSpan, &'a str, u32);

/// The places of the file `path` that name a type of the standard library or a verb that the
/// language performs, by the identity that the analysis resolved.
fn library_uses<'a>(analysis: &'a PackageAnalysis, path: &Path) -> Vec<LibraryUse<'a>> {
    let Some(index) = analysis.declarations() else { return Vec::new() };
    index
        .uses_in(path)
        .filter_map(|(span, entry)| {
            let token_type = match entry.kind {
                DeclarationKind::Intrinsic => INTRINSIC,
                DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::Pack
                    if entry.package == "std" =>
                {
                    TYPE
                }
                _ => return None,
            };
            Some((span, entry.name.as_str(), token_type))
        })
        .collect()
}

fn library_token_type(token: &Token, uses: &[LibraryUse<'_>]) -> Option<u32> {
    let TokenKind::Identifier(name) = &token.kind else { return None };
    uses.iter()
        .find(|(span, used, _)| {
            used == name && span.start <= token.span.start && token.span.end <= span.end
        })
        .map(|(_, _, token_type)| *token_type)
}

fn inactive_spans(source: &str, target: &TargetSpec) -> Vec<crate::lexer::SourceSpan> {
    let tokens = scan(source).0;
    let Ok(program) = crate::parser::parse(tokens) else { return Vec::new() };
    program
        .declarations
        .iter()
        .filter_map(|declaration| {
            let metadata = match declaration {
                crate::ast::TopLevelDecl::Verb(verb) => &verb.metadata,
                crate::ast::TopLevelDecl::ExternalVerb(verb) => &verb.metadata,
                _ => return None,
            };
            let inactive = metadata.iter().any(|attribute| {
                matches!(attribute, crate::ast::MetaAttribute::Target(selector)
                    if !target.matches_platform(selector))
            });
            inactive.then_some(match declaration {
                crate::ast::TopLevelDecl::Verb(verb) => verb.span,
                crate::ast::TopLevelDecl::ExternalVerb(verb) => verb.span,
                _ => unreachable!(),
            })
        })
        .collect()
}

fn token_type(tokens: &[crate::lexer::Token], index: usize) -> Option<u32> {
    let kind = &tokens[index].kind;
    if matches!(kind, TokenKind::Pack) {
        return Some(6);
    }
    if let TokenKind::Identifier(name) = kind {
        if matches!(name.as_str(), "append" | "copy" | "print" | "println") {
            return Some(INTRINSIC);
        }
        if matches!(
            name.as_str(),
            "Int"
                | "Bool"
                | "Char"
                | "String"
                | "Buffer"
                | "Array"
                | "Arena"
                | "Boxed"
                | "Option"
                | "Result"
                | "Map"
                | "Usize"
        ) {
            return Some(0);
        }
        if matches!(name.as_str(), "layout" | "fields" | "storage" | "at" | "little" | "big") {
            return Some(6);
        }
        if index > 0 && matches!(tokens[index - 1].kind, TokenKind::Pack) {
            return Some(7);
        }
        if index > 0
            && matches!(tokens[index - 1].kind, TokenKind::Erg | TokenKind::Abs)
            && index + 1 < tokens.len()
            && matches!(tokens[index + 1].kind, TokenKind::Colon)
        {
            return Some(8);
        }
    }
    match kind {
        TokenKind::IntType { .. } | TokenKind::FloatType { .. } | TokenKind::VoidType => Some(0),
        TokenKind::Integer { .. } | TokenKind::FloatLiteral { .. } => Some(1),
        TokenKind::True | TokenKind::False => Some(10),
        TokenKind::Erg => Some(2),
        TokenKind::Abs => Some(3),
        TokenKind::Dat => Some(4),
        TokenKind::Ins => Some(5),
        _ => operator_token_type(kind),
    }
}

fn operator_token_type(kind: &TokenKind) -> Option<u32> {
    matches!(
        kind,
        TokenKind::As
            | TokenKind::LessThan
            | TokenKind::LessEquals
            | TokenKind::GreaterThan
            | TokenKind::GreaterEquals
            | TokenKind::DoubleEquals
            | TokenKind::BangEquals
            | TokenKind::Bang
            | TokenKind::Percent
            | TokenKind::AndAnd
            | TokenKind::OrOr
            | TokenKind::Ampersand
            | TokenKind::Pipe
            | TokenKind::Caret
            | TokenKind::Tilde
            | TokenKind::ShiftLeft
            | TokenKind::ShiftRight
            | TokenKind::Plus
            | TokenKind::Minus
            | TokenKind::Star
            | TokenKind::PlusPercent
            | TokenKind::MinusPercent
            | TokenKind::StarPercent
            | TokenKind::PlusPipe
            | TokenKind::MinusPipe
            | TokenKind::StarPipe
            | TokenKind::Slash
            | TokenKind::PlusEquals
            | TokenKind::MinusEquals
            | TokenKind::StarEquals
            | TokenKind::PlusPercentEquals
            | TokenKind::MinusPercentEquals
            | TokenKind::StarPercentEquals
            | TokenKind::PlusPipeEquals
            | TokenKind::MinusPipeEquals
            | TokenKind::StarPipeEquals
            | TokenKind::SlashEquals
            | TokenKind::PercentEquals
            | TokenKind::AmpersandEquals
            | TokenKind::PipeEquals
            | TokenKind::CaretEquals
            | TokenKind::ShiftLeftEquals
            | TokenKind::ShiftRightEquals
    )
    .then_some(9)
}
