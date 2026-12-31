//! The declarations of the files that share a directory module with a document.
//!
//! The `.act` files of one directory module share its scope without an import
//! (ADR-0018, ADR-0110), so a name used in one file may be declared in another.
//! When the package of the document checks, the siblings and their declarations
//! are the compiler's own facts, the same ones `actus check` analyzed
//! (BUG-0184). Otherwise the siblings are found by reading the directory of a
//! module, and only names and ranges are taken from their syntax: no role and
//! no state is decided here.

use std::path::{Path, PathBuf};

use crate::ast::Program;
use crate::lexer::{SourceSpan, scan};
use crate::parser::parse;
use crate::project::check::OpenSources;

use super::definition::{identifier_span, top_level_span};
use super::package::{PackageAnalysis, same_file};

/// A sibling file with its text, as analyzed or as the overlays hold it.
pub(super) struct SiblingFile {
    pub(super) path: PathBuf,
    pub(super) source: String,
}

/// The place a sibling file declares a name: the span is the declared name.
pub(super) struct DeclarationSite {
    pub(super) path: PathBuf,
    pub(super) source: String,
    pub(super) span: SourceSpan,
}

/// The place a sibling file of `current` declares `name`, if one does. A
/// package that checks is the authority; a package that does not is read from
/// the syntax of the sibling files.
pub(super) fn declaration_site(
    current: &Path,
    name: &str,
    overlays: &OpenSources,
    package: Option<&PackageAnalysis>,
) -> Option<DeclarationSite> {
    if let Some(files) = checked_files(current, package) {
        return files.into_iter().find_map(|file| {
            let declared = file.facts.declarations.iter().filter(|fact| fact.name == name);
            let span = declared.filter_map(|fact| identifier_span(&file.source, fact.span, name));
            span.into_iter().next().map(|span| DeclarationSite {
                path: file.path.clone(),
                source: file.source.clone(),
                span,
            })
        });
    }
    scanned_files(current, overlays).into_iter().find_map(|file| {
        let program = parsed(&file)?;
        let span = top_level_span(&file.source, &program, name)?;
        Some(DeclarationSite { path: file.path, source: file.source, span })
    })
}

/// The names the sibling files of `current` declare.
pub(super) fn declared_names(
    current: &Path,
    overlays: &OpenSources,
    package: Option<&PackageAnalysis>,
) -> Vec<String> {
    if let Some(files) = checked_files(current, package) {
        return files
            .into_iter()
            .flat_map(|file| file.facts.declarations.iter().map(|fact| fact.name.clone()))
            .collect();
    }
    scanned_files(current, overlays)
        .iter()
        .filter_map(parsed)
        .flat_map(|program| super::module_scope::internal_symbols(&program))
        .collect()
}

/// The programs of the sibling files of `current`, for the members of their
/// types and the verbs that take them.
pub(super) fn sibling_programs(
    current: &Path,
    overlays: &OpenSources,
    package: Option<&PackageAnalysis>,
) -> Vec<Program> {
    sibling_files(current, overlays, package).iter().filter_map(parsed).collect()
}

/// The sibling files of `current` with their text.
pub(super) fn sibling_files(
    current: &Path,
    overlays: &OpenSources,
    package: Option<&PackageAnalysis>,
) -> Vec<SiblingFile> {
    match checked_files(current, package) {
        Some(files) => files
            .into_iter()
            .map(|file| SiblingFile { path: file.path.clone(), source: file.source.clone() })
            .collect(),
        None => scanned_files(current, overlays),
    }
}

/// The files of the package, in the directory of `current`, other than it;
/// `None` when the package does not check.
fn checked_files<'a>(
    current: &Path,
    package: Option<&'a PackageAnalysis>,
) -> Option<Vec<&'a crate::project::check::FileFacts>> {
    let directory = current.parent()?;
    let files = package.filter(|analysis| analysis.checks())?.package_files()?;
    Some(
        files
            .iter()
            .filter(|file| file.path.parent() == Some(directory) && !same_file(&file.path, current))
            .collect(),
    )
}

/// The `.act` files of the module directory of `current`, other than it, with
/// the text of the open documents: none when the directory is not a module
/// directory, whose facade is the file named like it.
fn scanned_files(current: &Path, overlays: &OpenSources) -> Vec<SiblingFile> {
    let Some(directory) = current.parent() else { return Vec::new() };
    let Some(facade) = directory.file_name().map(|name| format!("{}.act", name.to_string_lossy()))
    else {
        return Vec::new();
    };
    let facade = directory.join(facade);
    if !facade.is_file() && !overlays.contains_key(&facade) {
        return Vec::new();
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .chain(overlays.keys().cloned())
        .filter(|path| path.parent() == Some(directory))
        .filter(|path| path.extension().is_some_and(|extension| extension == "act"))
        .filter(|path| !same_file(path, current))
        .collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter_map(|path| {
            let source = super::module_scope::source_for_path(&path, overlays)?;
            Some(SiblingFile { path, source })
        })
        .collect()
}

fn parsed(file: &SiblingFile) -> Option<Program> {
    let (tokens, errors) = scan(&file.source);
    if !errors.is_empty() {
        return None;
    }
    parse(tokens).ok()
}
