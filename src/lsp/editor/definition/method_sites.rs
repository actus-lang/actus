//! The methods that a call can name when the analysis has no record of it: those that the document,
//! the files of its module and the modules that it imports declare under the name of the call.
//! REQ-DIAG-0037

use std::path::{Path, PathBuf};

use crate::ast::{Param, Program, ReturnType};
use crate::lexer::{SourceSpan, Token, TokenKind, scan};
use crate::parser::parse;
use crate::project::check::OpenSources;

use super::imports::imported_sources;
use super::lookup::{DefinitionLocation, location};
use super::written_names::identifier_span;
use crate::lsp::editor::declaration_index::DeclarationEntry;
use crate::lsp::editor::hover::verb_form;
use crate::lsp::editor::module_scope::source_for_path;
use crate::lsp::editor::package::PackageAnalysis;
use crate::lsp::editor::role_methods::{RoleMethodForm, methods_of};
use crate::lsp::editor::sibling_declarations::sibling_files;
use crate::lsp::editor::uri::path_to_file_uri;

/// A document, or another file that it can reach, with the program of its text.
pub(in crate::lsp::editor) struct ParsedText<'a> {
    pub(in crate::lsp::editor) path: &'a Path,
    pub(in crate::lsp::editor) uri: &'a str,
    pub(in crate::lsp::editor) source: &'a str,
    pub(in crate::lsp::editor) program: &'a Program,
}

/// A method of a role or of a performance, at the place that declares it.
pub(in crate::lsp::editor) struct MethodSite {
    pub(in crate::lsp::editor) uri: String,
    pub(in crate::lsp::editor) source: String,
    /// The place of the name.
    pub(in crate::lsp::editor) name_span: SourceSpan,
    /// `role Counter` or `perform Counter for Meter`.
    pub(in crate::lsp::editor) holder: String,
    pub(in crate::lsp::editor) name: String,
    pub(in crate::lsp::editor) params: Vec<Param>,
    pub(in crate::lsp::editor) return_type: Option<ReturnType>,
    pub(in crate::lsp::editor) documentation: Option<String>,
}

impl MethodSite {
    fn of(uri: &str, source: &str, method: RoleMethodForm<'_>) -> Option<Self> {
        Some(Self {
            uri: uri.to_owned(),
            source: source.to_owned(),
            name_span: identifier_span(source, method.span, method.name)?,
            holder: method.holder,
            name: method.name.to_owned(),
            params: method.params.to_vec(),
            return_type: method.return_type.cloned(),
            documentation: method.documentation,
        })
    }

    pub(in crate::lsp::editor) fn location(&self) -> DefinitionLocation {
        location(&self.uri, &self.source, self.name_span, self.documentation.clone())
    }

    /// The method under the declaration that holds it.
    pub(in crate::lsp::editor) fn signature(&self) -> String {
        let form = verb_form(&self.params, self.return_type.as_ref());
        format!("{}\nverb {}{form}", self.holder, self.name)
    }
}

/// The methods that the text of `text` declares.
fn sites_of(text: &ParsedText<'_>) -> Vec<MethodSite> {
    let methods = text.program.declarations.iter().flat_map(methods_of);
    methods.filter_map(|method| MethodSite::of(text.uri, text.source, method)).collect()
}

/// The method whose declaration writes its name at `offset` of `text`: that name is the method
/// itself, and never a verb of the module.
pub(in crate::lsp::editor) fn method_declared_at(
    text: &ParsedText<'_>,
    offset: usize,
) -> Option<MethodSite> {
    let covers = |site: &MethodSite| site.name_span.start <= offset && offset <= site.name_span.end;
    sites_of(text).into_iter().find(covers)
}

/// The place of the method that `entry` of the index is.
pub(in crate::lsp::editor) fn recorded_method(
    entry: &DeclarationEntry,
    overlays: &OpenSources,
) -> Option<MethodSite> {
    let source = source_for_path(&entry.path, overlays)?;
    let program = parse(scan(&source).0).ok()?;
    let uri = path_to_file_uri(&entry.path);
    let text = ParsedText { path: &entry.path, uri: &uri, source: &source, program: &program };
    sites_of(&text).into_iter().find(|site| site.name_span == entry.name_span)
}

/// The methods `name` that a call in `document` can name: a call finds a method by the type of its
/// performer, so the methods of an imported module need no `open`.
pub(in crate::lsp::editor) fn possible_methods(
    document: &ParsedText<'_>,
    name: &str,
    overlays: &OpenSources,
    package: Option<&PackageAnalysis>,
) -> Vec<MethodSite> {
    let mut sites = sites_of(document);
    let siblings = sibling_files(document.path, overlays, package).into_iter();
    let others = siblings.map(|file| (file.path, file.source));
    let imported = imported_sources(document.path, document.program, overlays);
    for (path, source) in others.chain(imported).collect::<Vec<(PathBuf, String)>>() {
        let Ok(program) = parse(scan(&source).0) else { continue };
        let uri = path_to_file_uri(&path);
        let text = ParsedText { path: &path, uri: &uri, source: &source, program: &program };
        sites.extend(sites_of(&text));
    }
    sites.retain(|site| site.name == name);
    sites
}

/// Whether the name at `offset` is the callee of a call that writes a participant `self`, which is
/// how a call reaches the method of a role. The name after `verb` is that of a declaration.
pub(in crate::lsp::editor) fn calls_performer(tokens: &[Token], offset: usize) -> bool {
    let callee = tokens.iter().position(|token| {
        token.span.start <= offset
            && offset <= token.span.end
            && matches!(token.kind, TokenKind::Identifier(_))
    });
    let Some(callee) = callee else { return false };
    let declares = callee > 0 && matches!(tokens[callee - 1].kind, TokenKind::Verb);
    let is_open = tokens.get(callee + 1).is_some_and(|t| matches!(t.kind, TokenKind::LeftParen));
    if declares || !is_open {
        return false;
    }
    let mut depth = 0_usize;
    for (index, token) in tokens.iter().enumerate().skip(callee + 1) {
        match &token.kind {
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace => depth += 1,
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                depth = depth.saturating_sub(1);
            }
            TokenKind::Identifier(label) if depth == 1 && label == "self" => {
                let next = tokens.get(index + 1).map(|next| &next.kind);
                if matches!(next, Some(TokenKind::Colon)) {
                    return true;
                }
            }
            _ => {}
        }
        if depth == 0 {
            return false;
        }
    }
    false
}
