use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::editor::package_analysis::PackageAnalysis;
use crate::ast::Program;
use crate::lexer::scan;
use crate::parser::parse;

pub(in crate::lsp) const MAX_PARSED_PROGRAMS: usize = 256;
const MAX_SEMANTIC_SNAPSHOTS: usize = 256;
/// A package analysis holds the plan of a whole package, so few are kept.
const MAX_PACKAGE_ANALYSES: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::lsp) enum ParseSnapshot {
    Valid(Program),
    Invalid,
}

#[derive(Clone, Debug)]
struct CachedProgram {
    version: i64,
    snapshot: ParseSnapshot,
    last_used: u64,
}

#[derive(Debug, Default)]
pub(in crate::lsp) struct QueryCache {
    parsed: BTreeMap<String, CachedProgram>,
    semantic: BTreeMap<(String, String), CachedSemantic>,
    packages: BTreeMap<(String, String), CachedPackage>,
    clock: u64,
}

#[derive(Clone, Debug)]
struct CachedSemantic {
    version: i64,
    generation: u64,
    result: serde_json::Value,
}

/// The package analysis of a document (`None` for a document that is not part
/// of a package) at one state of the workspace: any open, change or close of a
/// document may change what another document's analysis reads.
struct CachedPackage {
    generation: u64,
    analysis: Option<Arc<PackageAnalysis>>,
    last_used: u64,
}

impl std::fmt::Debug for CachedPackage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CachedPackage").field("generation", &self.generation).finish()
    }
}

impl QueryCache {
    pub(in crate::lsp) fn parse(&mut self, uri: &str, version: i64, source: &str) -> ParseSnapshot {
        self.clock = self.clock.saturating_add(1);
        if let Some(entry) = self.parsed.get_mut(uri)
            && entry.version == version
        {
            entry.last_used = self.clock;
            return entry.snapshot.clone();
        }
        let (tokens, errors) = scan(source);
        let snapshot = if errors.is_empty() {
            parse(tokens).map_or(ParseSnapshot::Invalid, ParseSnapshot::Valid)
        } else {
            ParseSnapshot::Invalid
        };
        self.parsed.insert(
            uri.to_owned(),
            CachedProgram { version, snapshot: snapshot.clone(), last_used: self.clock },
        );
        self.evict_oldest();
        snapshot
    }

    pub(in crate::lsp) fn invalidate(&mut self, uri: &str) {
        self.parsed.remove(uri);
        self.semantic.retain(|(cached_uri, _), _| cached_uri != uri);
        self.packages.retain(|(cached_uri, _), _| cached_uri != uri);
    }

    /// The package analysis kept for `uri` at workspace `generation`: the
    /// outer `None` is a miss, the inner one a document outside a package.
    pub(in crate::lsp) fn package(
        &mut self,
        uri: &str,
        target: &str,
        generation: u64,
    ) -> Option<Option<Arc<PackageAnalysis>>> {
        self.clock = self.clock.saturating_add(1);
        let entry = self.packages.get_mut(&(uri.to_owned(), target.to_owned()))?;
        if entry.generation != generation {
            return None;
        }
        entry.last_used = self.clock;
        Some(entry.analysis.clone())
    }

    pub(in crate::lsp) fn store_package(
        &mut self,
        uri: &str,
        target: &str,
        generation: u64,
        analysis: Option<Arc<PackageAnalysis>>,
    ) {
        self.clock = self.clock.saturating_add(1);
        self.packages.insert(
            (uri.to_owned(), target.to_owned()),
            CachedPackage { generation, analysis, last_used: self.clock },
        );
        while self.packages.len() > MAX_PACKAGE_ANALYSES {
            let Some(key) = self
                .packages
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.packages.remove(&key);
        }
    }

    pub(in crate::lsp) fn semantic(
        &self,
        uri: &str,
        target: &str,
        version: i64,
        generation: u64,
    ) -> Option<serde_json::Value> {
        self.semantic.get(&(uri.to_owned(), target.to_owned())).and_then(|entry| {
            (entry.version == version && entry.generation == generation)
                .then(|| entry.result.clone())
        })
    }

    pub(in crate::lsp) fn store_semantic(
        &mut self,
        uri: &str,
        target: &str,
        version: i64,
        generation: u64,
        result: serde_json::Value,
    ) {
        self.semantic.insert(
            (uri.to_owned(), target.to_owned()),
            CachedSemantic { version, generation, result },
        );
        while self.semantic.len() > MAX_SEMANTIC_SNAPSHOTS {
            let Some(key) = self.semantic.keys().next().cloned() else { break };
            self.semantic.remove(&key);
        }
    }

    fn evict_oldest(&mut self) {
        while self.parsed.len() > MAX_PARSED_PROGRAMS {
            let Some(uri) = self
                .parsed
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(uri, _)| uri.clone())
            else {
                return;
            };
            self.parsed.remove(&uri);
        }
    }
}
