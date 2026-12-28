//! Hover by identity: a declaration that has a twin in the package is shown with
//! its qualified name, and a name that several modules offer lists each offer
//! (REQ-DIAG-0019, REQ-DIAG-0020).

use std::path::Path;

use super::super::declaration_index::{DeclarationEntry, DeclarationKind};
use super::super::definition::MethodSite;
use super::super::package::PackageAnalysis;
use super::formatting::format_markdown;
use super::model::SymbolInfo;

/// The hover of the declaration that the place at `offset` of `path` names, when
/// another declaration of the package has its name: the signature is written
/// with the module that declares it (`verb left::make(abs n: Int) -> left::Header`;
/// a type that two modules declare is already spelled `left::Header`). A method is shown under
/// the role or the performance that holds it. `None` for a declaration of a module with no twin,
/// whose hover is the one of a unique name.
///
/// REQ-DIAG-0020, REQ-DIAG-0036
pub(super) fn qualified_hover(
    analysis: &PackageAnalysis,
    path: &Path,
    offset: usize,
) -> Option<String> {
    let index = analysis.declarations()?;
    let named = index.use_at(path, offset)?;
    let entry = index.entry(named)?;
    if entry.kind != DeclarationKind::Method && !index.has_twin(named) {
        return None;
    }
    let info = SymbolInfo {
        signature: qualified_signature(entry)?,
        span: entry.name_span,
        documentation: entry.documentation.clone(),
    };
    Some(format_markdown(&info, "", 0))
}

fn qualified_signature(entry: &DeclarationEntry) -> Option<String> {
    let signature = entry.signature.clone()?;
    let is_method = entry.kind == DeclarationKind::Method;
    if is_method || !entry.kind.is_verb() || entry.module_path == "<root>" {
        return Some(signature);
    }
    let bare = format!("verb {}", entry.name);
    let qualified = format!("verb {}::{}", entry.module_path, entry.name);
    Some(signature.replacen(&bare, &qualified, 1))
}

/// The hover of the method that `site` declares.
pub(super) fn method_hover(site: &MethodSite) -> String {
    let info = SymbolInfo {
        signature: site.signature(),
        span: site.name_span,
        documentation: site.documentation.clone(),
    };
    format_markdown(&info, "", 0)
}

/// The hover of a call that has no record: the verb `name` that a call without a performer would
/// name, `verb`, and each method that the call can name.
///
/// REQ-DIAG-0037
pub(super) fn possible_callees_hover(
    name: &str,
    verb: Option<String>,
    methods: &[MethodSite],
) -> String {
    let blocks = verb.into_iter().chain(methods.iter().map(method_hover)).collect::<Vec<_>>();
    if let [only] = blocks.as_slice() {
        return only.clone();
    }
    let reason = "the analysis of the package has no record of this call";
    format!("`{name}` can name each of these: {reason}.\n\n{}", blocks.join("\n\n---\n\n"))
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
