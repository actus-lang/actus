use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::ast::{DeclarationId, DeclarationIdentity};
use crate::lexer::SourceSpan;
use crate::modules::AnalyzedPlan;
use crate::session::CompilationSession;

use super::super::definition::identifier_span;
use super::entries::{RawEntry, collect_entries};
use super::use_sites::collect_uses;

/// What a declaration is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::lsp) enum DeclarationKind {
    Verb,
    /// A verb that the language performs (REQ-TYPE-0043).
    Intrinsic,
    Struct,
    Enum,
    Pack,
    Role,
}

impl DeclarationKind {
    /// Whether the declaration is a verb, which a call names.
    pub(in crate::lsp) fn is_verb(self) -> bool {
        matches!(self, Self::Verb | Self::Intrinsic)
    }
}

/// One declaration of a package: where it is written and what names it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::lsp) struct DeclarationEntry {
    pub(in crate::lsp) kind: DeclarationKind,
    /// The name as the declaring module writes it (`Header`, never `left::Header`).
    pub(in crate::lsp) name: String,
    /// The package and the module path of the identity: the module as an importer
    /// writes it (`left`), empty for the root module of the program.
    pub(in crate::lsp) package: String,
    pub(in crate::lsp) module_path: String,
    /// The file that holds the declaration and the span of its name in that file.
    pub(in crate::lsp) path: PathBuf,
    pub(in crate::lsp) name_span: SourceSpan,
    pub(in crate::lsp) documentation: Option<String>,
    /// The signature as the analysis spells it: a type that two modules declare is
    /// written `module::Name`, a verb keeps its bare name.
    pub(in crate::lsp) signature: Option<String>,
}

/// A place in a file that names a declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::lsp) struct UseSite {
    pub(in crate::lsp) span: SourceSpan,
    pub(in crate::lsp) id: DeclarationId,
}

/// The declarations of the programs of an analysis by identity, and the places
/// of the files that use them.
#[derive(Debug, Default)]
pub(in crate::lsp) struct DeclarationIndex {
    entries: BTreeMap<DeclarationId, DeclarationEntry>,
    uses: BTreeMap<PathBuf, Vec<UseSite>>,
}

impl DeclarationIndex {
    /// The index of an analyzed plan. A span of a program is a position in the
    /// compilation session, and the session's source map turns it into a file
    /// and a place in that file.
    ///
    /// REQ-DIAG-0018
    pub(in crate::lsp) fn build(plan: &AnalyzedPlan, session: &CompilationSession) -> Self {
        let mut index = Self::default();
        let map = session.source_map().lock();
        let locate = |span: SourceSpan| {
            let (path, start, _) = map.file_containing(span.start)?;
            let local = SourceSpan::new(span.start - start, span.end.saturating_sub(start));
            Some((path.to_path_buf(), local))
        };
        for program in &plan.programs {
            for raw in collect_entries(&program.written) {
                index.add_entry(raw, &map);
            }
            for (span, id) in collect_uses(&program.written) {
                if let Some((path, span)) = locate(span) {
                    index.add_use(path, UseSite { span, id });
                }
            }
        }
        index.sort_uses();
        index
    }

    fn add_entry(&mut self, raw: RawEntry, map: &crate::source_map::SourceMap) {
        let DeclarationIdentity::Declaration(path) = raw.id.identity() else { return };
        let Some((file, start, source)) = map.file_containing(raw.span.start) else { return };
        let local = SourceSpan::new(raw.span.start - start, raw.span.end.saturating_sub(start));
        let Some(name_span) = identifier_span(source, local, path.name()) else { return };
        self.entries.entry(raw.id).or_insert_with(|| DeclarationEntry {
            kind: raw.kind,
            name: path.name().to_owned(),
            package: path.package().to_owned(),
            module_path: path.module_path().to_owned(),
            path: file.to_path_buf(),
            name_span,
            documentation: raw.documentation,
            signature: raw.signature,
        });
    }

    fn add_use(&mut self, path: PathBuf, site: UseSite) {
        let sites = self.uses.entry(path).or_default();
        if !sites.contains(&site) {
            sites.push(site);
        }
    }

    fn sort_uses(&mut self) {
        for sites in self.uses.values_mut() {
            sites.sort_by_key(|site| (site.span.start, site.span.end));
        }
    }

    /// The declaration `id` names.
    pub(in crate::lsp) fn entry(&self, id: DeclarationId) -> Option<&DeclarationEntry> {
        self.entries.get(&id)
    }

    /// Whether another declaration of the package has the name of `id`, so the
    /// name alone does not say which one is meant.
    ///
    /// REQ-DIAG-0020
    pub(in crate::lsp) fn has_twin(&self, id: DeclarationId) -> bool {
        let Some(entry) = self.entries.get(&id) else { return false };
        self.entries.iter().any(|(other, found)| *other != id && found.name == entry.name)
    }

    /// Whether the module `module_path` declares `name` and another module of the
    /// package declares it too.
    ///
    /// REQ-DIAG-0021
    pub(in crate::lsp) fn has_twin_named(&self, module_path: &str, name: &str) -> bool {
        let named = |found: &&DeclarationEntry| found.name == name;
        let in_module = self.entries.values().filter(named).any(|e| e.module_path == module_path);
        in_module && self.entries.values().filter(named).any(|e| e.module_path != module_path)
    }

    /// The uses of the file `path`, each with the declaration it names.
    pub(in crate::lsp) fn uses_in<'a>(
        &'a self,
        path: &Path,
    ) -> impl Iterator<Item = (SourceSpan, &'a DeclarationEntry)> {
        let sites = self.uses.get(path).map(Vec::as_slice).unwrap_or_default();
        sites.iter().filter_map(|site| Some((site.span, self.entries.get(&site.id)?)))
    }

    /// The declaration that the place at `offset` of the file `path` names: the
    /// innermost use that covers it.
    ///
    /// REQ-DIAG-0018
    pub(in crate::lsp) fn use_at(&self, path: &Path, offset: usize) -> Option<DeclarationId> {
        self.uses
            .get(path)?
            .iter()
            .filter(|site| site.span.start <= offset && offset <= site.span.end)
            .min_by_key(|site| site.span.end - site.span.start)
            .map(|site| site.id)
    }
}
