use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::ast::{DeclarationId, DeclarationIdentity, RoleId, TypeId};
use crate::lexer::SourceSpan;
use crate::modules::AnalyzedPlan;
use crate::semantic::{CallableId, Callee, MethodId};
use crate::session::{CompilationSession, SourceMap};

use super::super::definition::{identifier_span, written_name, written_variant};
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
    /// A verb that a role declares or a type performs. Its role reaches it: it is no name of its
    /// module.
    Method,
}

impl DeclarationKind {
    /// Whether the declaration is a verb, which a call names.
    pub(in crate::lsp) fn is_verb(self) -> bool {
        matches!(self, Self::Verb | Self::Intrinsic | Self::Method)
    }
}

/// What a place of a file names.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::lsp) enum NamedDeclaration {
    /// A declaration of a module.
    Declaration(DeclarationId),
    /// A method as its role declares it: a call on a participant whose type the program does not
    /// say there, a type parameter or a `dynamic` one, names it.
    RoleMethod(MethodId),
    /// The method that the type `performer` performs.
    PerformedMethod { method: MethodId, performer: TypeId },
}

impl NamedDeclaration {
    /// What a call names whose recorded callee is `callee`; `None` for an action of the language,
    /// which has no body.
    /// REQ-DIAG-0036
    pub(super) fn of_callee(callee: &Callee) -> Option<Self> {
        match callee {
            Callee::Callable(callable) => Self::of_callable(callable.clone()),
            Callee::Bound { method, .. } | Callee::Dynamic { method } => {
                Some(Self::RoleMethod(method.clone()))
            }
            Callee::Language(_) => None,
        }
    }

    /// The declaration whose body `callable` is: that of the generic verb for an instance of it.
    pub(in crate::lsp::editor) fn of_callable(callable: CallableId) -> Option<Self> {
        Some(match callable {
            CallableId::Verb { verb, .. } => Self::Declaration(verb),
            CallableId::Performed { method, target } => {
                Self::PerformedMethod { method, performer: target }
            }
        })
    }

    /// The method of a role that this is, however it is reached.
    pub(in crate::lsp) fn method(&self) -> Option<&MethodId> {
        match self {
            Self::Declaration(_) => None,
            Self::RoleMethod(method) | Self::PerformedMethod { method, .. } => Some(method),
        }
    }

    /// The declaration of a module that this is, or whose method it is; `None` for a method of a
    /// role of the language.
    fn declaration(&self) -> Option<DeclarationId> {
        match self {
            Self::Declaration(id) => Some(*id),
            Self::RoleMethod(method) | Self::PerformedMethod { method, .. } => match method.role {
                RoleId::Declared(role) => Some(role),
                RoleId::Drop => None,
            },
        }
    }
}

/// One declaration of a package: where it is written and what names it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::lsp) struct DeclarationEntry {
    pub(in crate::lsp) kind: DeclarationKind,
    /// The name as the declaring module writes it (`Header`, never `left::Header`).
    pub(in crate::lsp) name: String,
    /// The package and the module path of the identity: the module as an importer
    /// writes it (`left`), empty for the root module of the program. A method has those of its
    /// role, and none when the role is one of the language.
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

/// A place in a file that leads to a declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::lsp) struct UseSite {
    pub(in crate::lsp) span: SourceSpan,
    pub(in crate::lsp) named: NamedDeclaration,
}

/// The declarations of the programs of an analysis by identity, and the places
/// of the files that use them.
#[derive(Debug, Default)]
pub(in crate::lsp) struct DeclarationIndex {
    entries: BTreeMap<NamedDeclaration, DeclarationEntry>,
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
        for program in &plan.programs {
            for raw in collect_entries(&program.written) {
                index.add_entry(raw, &map);
            }
        }
        for program in &plan.programs {
            for (span, named) in collect_uses(&program.written, &program.bodies) {
                index.add_use(span, named, &map);
            }
        }
        index.sort_uses();
        index
    }

    fn add_entry(&mut self, raw: RawEntry, map: &SourceMap) {
        let (package, module_path) = match raw.named.declaration().map(|id| id.identity()) {
            Some(DeclarationIdentity::Declaration(path)) => (path.package(), path.module_path()),
            Some(_) => return,
            None => ("", ""),
        };
        let Some((file, start, source)) = map.file_containing(raw.span.start) else { return };
        let local = SourceSpan::new(raw.span.start - start, raw.span.end.saturating_sub(start));
        let Some(name_span) = identifier_span(source, local, &raw.name) else { return };
        if raw.kind == DeclarationKind::Method {
            // The name in the role or in the performance is the method itself.
            let site = UseSite { span: name_span, named: raw.named.clone() };
            self.add_site(file.to_path_buf(), site);
        }
        self.entries.entry(raw.named).or_insert_with(|| DeclarationEntry {
            kind: raw.kind,
            name: raw.name,
            package: package.to_owned(),
            module_path: module_path.to_owned(),
            // A source root `.` is no part of the address that a client has for the file.
            path: file.components().collect(),
            name_span,
            documentation: raw.documentation,
            signature: raw.signature,
        });
    }

    /// Adds the use of `named` at `span` of the session: the place of the name that is written there,
    /// and that of a variant after the name of its enum.
    ///
    /// REQ-DIAG-0018
    fn add_use(&mut self, span: SourceSpan, named: NamedDeclaration, map: &SourceMap) {
        let Some(entry) = self.entries.get(&named) else { return };
        let Some((file, start, source)) = map.file_containing(span.start) else { return };
        let local = SourceSpan::new(span.start - start, span.end.saturating_sub(start));
        let Some(span) = written_name(source, local, &entry.name) else { return };
        if entry.kind == DeclarationKind::Enum
            && let Some(variant) = written_variant(source, SourceSpan::new(span.end, local.end))
        {
            self.add_site(file.to_path_buf(), UseSite { span: variant, named: named.clone() });
        }
        self.add_site(file.to_path_buf(), UseSite { span, named });
    }

    fn add_site(&mut self, path: PathBuf, site: UseSite) {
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

    /// The declaration that `named` is.
    pub(in crate::lsp) fn entry(&self, named: &NamedDeclaration) -> Option<&DeclarationEntry> {
        self.entries.get(named)
    }

    /// The declarations of `method`: that of its role, and one for each type that performs it.
    /// REQ-DIAG-0036
    pub(in crate::lsp) fn declarations_of<'a>(
        &'a self,
        method: &'a MethodId,
    ) -> impl Iterator<Item = &'a DeclarationEntry> {
        let entries = self.entries.iter();
        entries.filter(|(named, _)| named.method() == Some(method)).map(|(_, entry)| entry)
    }

    /// Whether another declaration of a module of the package has the name of `named`, which one
    /// declares too, so the name alone does not say which one is meant.
    ///
    /// REQ-DIAG-0020
    pub(in crate::lsp) fn has_twin(&self, named: &NamedDeclaration) -> bool {
        let Some(entry) = self.entries.get(named) else { return false };
        entry.kind != DeclarationKind::Method
            && self.entries.iter().any(|(other, found)| {
                other != named && other.method().is_none() && found.name == entry.name
            })
    }

    /// Whether the module `module_path` declares `name` and another module of the
    /// package declares it too.
    ///
    /// REQ-DIAG-0021
    pub(in crate::lsp) fn has_twin_named(&self, module_path: &str, name: &str) -> bool {
        let named =
            |found: &&DeclarationEntry| found.kind != DeclarationKind::Method && found.name == name;
        let in_module = self.entries.values().filter(named).any(|e| e.module_path == module_path);
        in_module && self.entries.values().filter(named).any(|e| e.module_path != module_path)
    }

    /// The uses of the file `path`, each with the declaration it names.
    pub(in crate::lsp) fn uses_in<'a>(
        &'a self,
        path: &Path,
    ) -> impl Iterator<Item = (SourceSpan, &'a DeclarationEntry)> {
        let sites = self.uses.get(path).map(Vec::as_slice).unwrap_or_default();
        sites.iter().filter_map(|site| Some((site.span, self.entries.get(&site.named)?)))
    }

    /// The declaration that the place at `offset` of the file `path` leads to: the innermost use that
    /// covers it.
    ///
    /// REQ-DIAG-0018
    pub(in crate::lsp) fn use_at(&self, path: &Path, offset: usize) -> Option<&NamedDeclaration> {
        self.uses
            .get(path)?
            .iter()
            .filter(|site| site.span.start <= offset && offset <= site.span.end)
            .min_by_key(|site| site.span.end - site.span.start)
            .map(|site| &site.named)
    }
}
