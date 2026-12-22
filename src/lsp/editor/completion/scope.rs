//! What completion knows about the program around the cursor.
//!
//! A person asks for completion while the line is unfinished (`adapters::`,
//! `erg x = foo`), so the current text rarely parses. The program completion
//! reads is, in this order: the program of the current text; the program of
//! the current text without the line of the cursor, which keeps every offset
//! of the text; or the program the document last parsed to, whose offsets are
//! stale and are never used to place the cursor (BUG-0184).
//!
//! The bindings come from the facts of the package analysis, the one
//! `actus check` runs, when the package checks now or checked last; otherwise
//! from the analysis of the document alone, and last from the syntax, where
//! only the names are known and no role or state is decided.

use std::sync::Arc;

use serde_json::json;

use super::items::{Context, access_name, ownership_name, role_name};
use crate::ast::{Block, Program, Stmt, TopLevelDecl, VerbDecl};
use crate::lexer::{SourceSpan, scan};
use crate::lsp::editor::package::PackageAnalysis;
use crate::lsp::editor::query_cache::ParseSnapshot;
use crate::parser::parse;

/// The program completion reads, with what is known about its package.
pub(super) struct CompletionScope {
    /// The program, filtered for the target and with its names resolved.
    pub(super) program: Program,
    /// Whether the offsets of the program are those of the current text.
    pub(super) current: bool,
    pub(super) analysis: Option<Arc<PackageAnalysis>>,
}

/// The scope of completion at byte `offset` of `source`, or `None` when the
/// document has no program at all.
pub(super) fn scope_at(
    uri: &str,
    source: &str,
    offset: Option<usize>,
    context: &Context<'_>,
) -> Option<CompletionScope> {
    let store = context.store;
    let (program, current, analysis) = match store.parse_snapshot(uri)? {
        ParseSnapshot::Valid(program) => {
            let analysis = store
                .package_analysis(uri, context.target, &program)
                .filter(|analysis| analysis.checks())
                .or_else(|| store.last_checked_package(uri));
            (program, true, analysis)
        }
        ParseSnapshot::Invalid => {
            let recovered = offset.and_then(|offset| program_without_line(source, offset));
            let analysis = store.last_checked_package(uri);
            match recovered {
                Some(program) => (program, true, analysis),
                None => (store.last_valid_program(uri)?, false, analysis),
            }
        }
    };
    let program = super::items::resolved_program(&program, context.target)?;
    Some(CompletionScope { program, current, analysis })
}

/// The program of `source` with the line that holds `offset` blanked, the
/// line being typed. The blank keeps every other offset where it was.
fn program_without_line(source: &str, offset: usize) -> Option<Program> {
    let start = source.get(..offset)?.rfind('\n').map_or(0, |index| index + 1);
    let end = source[offset..].find('\n').map_or(source.len(), |index| offset + index);
    let blanked = format!("{}{}{}", &source[..start], " ".repeat(end - start), &source[end..]);
    let (tokens, errors) = scan(&blanked);
    if !errors.is_empty() {
        return None;
    }
    parse(tokens).ok()
}

impl CompletionScope {
    /// The verb whose text holds `offset`, when the offsets are current.
    pub(super) fn enclosing_verb(&self, offset: usize) -> Option<&VerbDecl> {
        if !self.current {
            return None;
        }
        self.program.declarations.iter().find_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if verb.span.start <= offset && offset <= verb.span.end => {
                Some(verb)
            }
            _ => None,
        })
    }

    /// The completion items of the parameters and bindings the cursor sees:
    /// those of the verb around it, or every binding of the file when the
    /// cursor is outside a verb.
    pub(super) fn binding_items(&self, offset: usize) -> Vec<serde_json::Value> {
        if !self.current {
            return Vec::new();
        }
        let verb = self.enclosing_verb(offset);
        if let Some(items) = self.package_binding_items(verb) {
            return items;
        }
        if let Ok(model) = crate::semantic::analyze(&self.program) {
            return model
                .bindings
                .iter()
                .enumerate()
                .filter(|(_, binding)| verb.is_none_or(|verb| within(binding.span, verb.span)))
                .map(|(index, binding)| {
                    let type_name = model
                        .binding_type_names
                        .get(&index)
                        .map(super::items::format_type_name)
                        .or_else(|| binding.ty.map(|ty| ty.spec().name.to_owned()))
                        .unwrap_or_else(|| "inferred".to_owned());
                    binding_item(
                        &binding.name,
                        &binding.role,
                        &type_name,
                        ownership_name(&binding.ownership),
                        access_name(&binding.access),
                    )
                })
                .collect();
        }
        verb.map_or_else(Vec::new, syntax_binding_items)
    }

    /// The bindings of the package analysis, restricted to `verb` when there
    /// is one: the verb is found again in the facts by its name, because the
    /// spans of the facts belong to the text that was analyzed.
    fn package_binding_items(&self, verb: Option<&VerbDecl>) -> Option<Vec<serde_json::Value>> {
        let facts = &self.analysis.as_ref()?.opened_file_facts()?.facts;
        let bounds = verb.and_then(|verb| {
            facts.declarations.iter().find(|fact| fact.name == verb.name).map(|fact| fact.span)
        });
        Some(
            facts
                .bindings
                .iter()
                .filter(|binding| bounds.is_none_or(|bounds| within(binding.span, bounds)))
                .map(|binding| {
                    binding_item(
                        &binding.name,
                        &binding.role,
                        &binding.type_name,
                        ownership_name(&binding.ownership),
                        access_name(&binding.access),
                    )
                })
                .collect(),
        )
    }
}

fn within(inner: SourceSpan, outer: SourceSpan) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn binding_item(
    name: &str,
    role: &crate::ast::Role,
    type_name: &str,
    ownership: &str,
    access: &str,
) -> serde_json::Value {
    json!({
        "label": name,
        "kind": 6,
        "detail": format!("{} {name}: {type_name} [{ownership}; {access}]", role_name(role)),
        "data": {"kind": "binding", "symbol": name},
    })
}

/// The names the syntax of `verb` introduces: its parameters and its local
/// declarations. The syntax says nothing about their roles or states here.
fn syntax_binding_items(verb: &VerbDecl) -> Vec<serde_json::Value> {
    let mut names: Vec<&str> = verb.params.iter().map(|param| param.name.as_str()).collect();
    declared_names(&verb.body, &mut names);
    names
        .into_iter()
        .map(|name| {
            json!({
                "label": name,
                "kind": 6,
                "detail": "binding (the package does not check)",
                "data": {"kind": "binding", "symbol": name},
            })
        })
        .collect()
}

fn declared_names<'a>(block: &'a Block, names: &mut Vec<&'a str>) {
    for statement in &block.statements {
        match statement {
            Stmt::OwnerDecl { name, .. } => names.push(name),
            Stmt::Loop(nested) | Stmt::Block(nested) => declared_names(nested, names),
            Stmt::ForRange { binding, body, .. } | Stmt::ForArray { binding, body, .. } => {
                names.push(&binding.name);
                declared_names(body, names);
            }
            Stmt::If { then_branch, else_branch, .. } => {
                declared_names(then_branch, names);
                if let Some(crate::ast::IfBranch::Block(block)) = else_branch {
                    declared_names(block, names);
                }
            }
            _ => {}
        }
    }
}
