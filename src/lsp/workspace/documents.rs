use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::editor::package_analysis::{PackageAnalysis, analyze_package};
use super::super::queries::cache::{ParseSnapshot, QueryCache};
use super::position::{LspRange, byte_range};
use super::published::PublishedDiagnostics;
use super::state::{MAX_DOCUMENT_BYTES, MAX_OPEN_DOCUMENTS, WorkspaceModel};
use crate::ast::Program;
use crate::configuration::LoadPolicy;
use crate::project::check::OpenSources;
use crate::target::TargetSpec;

#[derive(Clone, Debug)]
pub struct Document {
    pub version: i64,
    pub text: String,
}

#[derive(Default)]
pub struct DocumentStore {
    documents: BTreeMap<String, Document>,
    workspace: WorkspaceModel,
    cache: std::cell::RefCell<QueryCache>,
    published: PublishedDiagnostics,
    /// What was last known good per open document, kept while the current
    /// text does not parse or its package does not check (BUG-0184).
    last_good: std::cell::RefCell<BTreeMap<String, LastGood>>,
    /// How the projects of the open documents are loaded: read-only, with the
    /// registry context of the command line that started the server.
    load_policy: LoadPolicy,
}

/// The last parsed program and the last package analysis that checked for one
/// document. Its spans belong to the text it was made from, not to the text
/// the document has now.
#[derive(Default)]
struct LastGood {
    program: Option<Program>,
    package: Option<Arc<PackageAnalysis>>,
}

impl DocumentStore {
    /// A store whose documents load their projects under `policy`.
    pub(crate) fn with_load_policy(policy: LoadPolicy) -> Self {
        let mut store = Self { load_policy: policy.clone(), ..Self::default() };
        store.workspace.set_load_policy(policy);
        store
    }

    pub(crate) fn load_policy(&self) -> &LoadPolicy {
        &self.load_policy
    }

    pub fn open(&mut self, uri: String, version: i64, text: String) -> Result<(), String> {
        if text.len() > MAX_DOCUMENT_BYTES {
            return Err(format!("document exceeds {MAX_DOCUMENT_BYTES} byte limit"));
        }
        let old_length = self.documents.get(&uri).map(|document| document.text.len());
        if let Some(old_length) = old_length {
            let current_version = self.documents.get(&uri).expect("document exists").version;
            if version <= current_version {
                return Err(format!(
                    "stale document version for `{uri}`: current {current_version}, received {version}"
                ));
            }
            self.workspace.replace(&uri, old_length, text.len())?;
            self.cache.borrow_mut().invalidate(&uri);
        } else {
            if self.documents.len() >= MAX_OPEN_DOCUMENTS {
                return Err(format!("workspace has more than {MAX_OPEN_DOCUMENTS} open documents"));
            }
            self.workspace.open(&uri, self.documents.len() + 1, &text)?;
        }
        self.documents.insert(uri.clone(), Document { version, text });
        self.workspace.refresh(&self.documents);
        self.parse_snapshot(&uri);
        Ok(())
    }

    pub fn close(&mut self, uri: &str) {
        if let Some(document) = self.documents.remove(uri) {
            self.cache.borrow_mut().invalidate(uri);
            self.last_good.borrow_mut().remove(uri);
            self.workspace.close(uri, document.text.len());
            self.workspace.refresh(&self.documents);
        }
    }

    pub fn change(
        &mut self,
        uri: &str,
        version: i64,
        changes: &[ContentChange],
    ) -> Result<(), String> {
        let document =
            self.documents.get(uri).ok_or_else(|| format!("document `{uri}` is not open"))?;
        if version <= document.version {
            return Err(format!(
                "stale document version for `{uri}`: current {}, received {version}",
                document.version
            ));
        }
        let mut updated_text = document.text.clone();
        for change in changes {
            if let Some(range) = &change.range {
                let bytes = byte_range(&updated_text, range)
                    .ok_or_else(|| "invalid document change range".to_owned())?;
                updated_text.replace_range(bytes, &change.text);
            } else {
                updated_text = change.text.clone();
            }
        }
        self.workspace.replace(uri, document.text.len(), updated_text.len())?;
        self.cache.borrow_mut().invalidate(uri);
        let document = self.documents.get_mut(uri).expect("document checked above");
        document.text = updated_text;
        document.version = version;
        self.workspace.refresh(&self.documents);
        self.parse_snapshot(uri);
        Ok(())
    }

    pub(in crate::lsp) fn published_mut(&mut self) -> &mut PublishedDiagnostics {
        &mut self.published
    }

    pub fn get(&self, uri: &str) -> Option<&Document> {
        self.documents.get(uri)
    }

    pub(in crate::lsp) fn documents_snapshot(&self) -> Vec<(String, Document)> {
        self.documents.iter().map(|(uri, document)| (uri.clone(), document.clone())).collect()
    }

    pub fn set_target(&mut self, target: &TargetSpec) {
        self.workspace.set_target(&target.triple().to_string());
    }

    pub fn workspace_generation(&self) -> u64 {
        self.workspace.generation()
    }

    pub(crate) fn source_overlays(&self) -> OpenSources {
        OpenSources::new(self.workspace.overlays(&self.documents), self.load_policy.clone())
    }

    pub(in crate::lsp) fn parse_snapshot(&self, uri: &str) -> Option<ParseSnapshot> {
        let document = self.documents.get(uri)?;
        let snapshot = self.cache.borrow_mut().parse(uri, document.version, &document.text);
        if let ParseSnapshot::Valid(program) = &snapshot {
            self.last_good.borrow_mut().entry(uri.to_owned()).or_default().program =
                Some(program.clone());
        }
        Some(snapshot)
    }

    /// The program the document last parsed to, whatever its text is now.
    pub(in crate::lsp) fn last_valid_program(&self, uri: &str) -> Option<Program> {
        self.last_good.borrow().get(uri)?.program.clone()
    }

    /// The last analysis of the package of the document that checked.
    pub(in crate::lsp) fn last_checked_package(&self, uri: &str) -> Option<Arc<PackageAnalysis>> {
        self.last_good.borrow().get(uri)?.package.clone()
    }

    pub(in crate::lsp) fn cached_semantic(
        &self,
        uri: &str,
        target: &str,
        version: i64,
    ) -> Option<serde_json::Value> {
        self.cache.borrow().semantic(uri, target, version, self.workspace.generation())
    }

    pub(in crate::lsp) fn cache_semantic(
        &self,
        uri: &str,
        target: &str,
        version: i64,
        result: serde_json::Value,
    ) {
        let generation = self.workspace.generation();
        self.cache.borrow_mut().store_semantic(uri, target, version, generation, result);
    }

    /// The analysis of the package of the open document `uri`, whose parsed
    /// form is `program`: the one kept for the current state of the workspace,
    /// or a new one that is kept. `None` when the document is not open or is
    /// not part of a package. The diagnostics and the semantic queries of a
    /// document share this analysis, so a document is analyzed once per state
    /// of the workspace.
    pub(in crate::lsp) fn package_analysis(
        &self,
        uri: &str,
        target: &TargetSpec,
        program: &Program,
    ) -> Option<Arc<PackageAnalysis>> {
        self.documents.get(uri)?;
        let target_name = target.triple().to_string();
        let generation = self.workspace.generation();
        if let Some(kept) = self.cache.borrow_mut().package(uri, &target_name, generation) {
            return kept;
        }
        let analysis = analyze_package(uri, program, &self.source_overlays(), target).map(Arc::new);
        if let Some(checked) = analysis.as_ref().filter(|analysis| analysis.checks()) {
            self.last_good.borrow_mut().entry(uri.to_owned()).or_default().package =
                Some(Arc::clone(checked));
        }
        self.cache.borrow_mut().store_package(uri, &target_name, generation, analysis.clone());
        analysis
    }
}

#[derive(Clone, Debug)]
pub struct ContentChange {
    pub range: Option<LspRange>,
    pub text: String,
}
