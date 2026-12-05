//! Hover by identity: a declaration that has a twin in the package is shown with
//! its qualified name, and a name that several modules offer lists each offer
//! (REQ-DIAG-0019, REQ-DIAG-0020).

use std::path::Path;

use super::super::declaration_index::{DeclarationEntry, DeclarationKind};
use super::super::package_analysis::PackageAnalysis;
use super::formatting::format_markdown;
use super::model::SymbolInfo;

/// The hover of the declaration that the place at `offset` of `path` names, when
/// another declaration of the package has its name: the signature is written
/// with the module that declares it (`verb left::make(abs n: Int) -> left::Header`;
/// a type that two modules declare is already spelled `left::Header`). `None` for
/// a declaration with no twin, whose hover is the one of a unique name.
///
/// REQ-DIAG-0020
pub(super) fn qualified_hover(
    analysis: &PackageAnalysis,
    path: &Path,
    offset: usize,
) -> Option<String> {
    let index = analysis.declarations()?;
    let id = index.use_at(path, offset)?;
    if !index.has_twin(id) {
        return None;
    }
    let entry = index.entry(id)?;
    let info = SymbolInfo {
        signature: qualified_signature(entry)?,
        span: entry.name_span,
        documentation: entry.documentation.clone(),
    };
    Some(format_markdown(&info, "", 0))
}

fn qualified_signature(entry: &DeclarationEntry) -> Option<String> {
    let signature = entry.signature.clone()?;
    if entry.kind != DeclarationKind::Verb || entry.module_path == "<root>" {
        return Some(signature);
    }
    let bare = format!("verb {}", entry.name);
    let qualified = format!("verb {}::{}", entry.module_path, entry.name);
    Some(signature.replacen(&bare, &qualified, 1))
}

/// The hover of a name that several modules offer: each offer with the module that
/// makes it, and the qualified spellings that say which one is meant.
///
/// REQ-DIAG-0019
pub(super) fn candidates_hover(name: &str, offers: &[(String, SymbolInfo)]) -> String {
    let modules =
        offers.iter().map(|(module, _)| format!("`{module}`")).collect::<Vec<_>>().join(" and ");
    let spellings = offers
        .iter()
        .map(|(module, _)| format!("`{module}::{name}`"))
        .collect::<Vec<_>>()
        .join(" or ");
    let blocks = offers
        .iter()
        .map(|(module, info)| format!("From `{module}`:\n\n{}", format_markdown(info, "", 0)))
        .collect::<Vec<_>>()
        .join("\n\n---\n\n");
    format!("`{name}` is offered by {modules}; write {spellings}.\n\n{blocks}")
}
