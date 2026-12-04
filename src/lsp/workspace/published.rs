//! The diagnostics the server has published, per document that produced them.
//!
//! Analyzing one open document can produce diagnostics for other files (a
//! failure found in an imported module, BUG-0175). The server keeps, for each
//! document, the diagnostics its last analysis produced for each file URI, so
//! that a URI whose diagnostics disappeared is published empty on the next
//! analysis, and a URI is cleared when the last document that produced
//! diagnostics for it is closed. The diagnostics shown for a URI are those of
//! every document, without repetition.

use std::collections::{BTreeMap, BTreeSet};

use super::super::protocol::LspDiagnostic;

/// The diagnostics of one analysis, by the URI of the file they belong to.
pub(in crate::lsp) type ProducedDiagnostics = BTreeMap<String, Vec<LspDiagnostic>>;

/// What each open document last produced.
#[derive(Default)]
pub struct PublishedDiagnostics {
    by_document: BTreeMap<String, ProducedDiagnostics>,
}

impl PublishedDiagnostics {
    /// Records what the analysis of `document` produced in place of what it
    /// produced before. Returns, in order, every URI whose shown diagnostics
    /// may have changed: those of the old and of the new analysis.
    pub(in crate::lsp) fn record(
        &mut self,
        document: &str,
        produced: ProducedDiagnostics,
    ) -> Vec<String> {
        let mut touched: BTreeSet<String> = produced.keys().cloned().collect();
        if let Some(previous) = self.by_document.insert(document.to_owned(), produced) {
            touched.extend(previous.into_keys());
        }
        touched.into_iter().collect()
    }

    /// Forgets `document`, which is closed, and returns, in order, the URIs it
    /// had produced diagnostics for.
    pub(in crate::lsp) fn forget(&mut self, document: &str) -> Vec<String> {
        self.by_document
            .remove(document)
            .map(|previous| previous.into_keys().collect())
            .unwrap_or_default()
    }

    /// The diagnostics shown for `uri`: those every document produced for it,
    /// in the order of the documents, without repeated diagnostics.
    pub(in crate::lsp) fn shown(&self, uri: &str) -> Vec<LspDiagnostic> {
        let mut shown: Vec<LspDiagnostic> = Vec::new();
        for diagnostic in
            self.by_document.values().filter_map(|produced| produced.get(uri)).flatten()
        {
            if !shown.contains(diagnostic) {
                shown.push(diagnostic.clone());
            }
        }
        shown
    }

    /// The documents other than `document` that produced a diagnostic for
    /// the URI `document`, in order. Their diagnostics were computed from the
    /// text `document` had before it changed.
    pub(in crate::lsp) fn dependents_of(&self, document: &str) -> Vec<String> {
        self.by_document
            .iter()
            .filter(|(other, produced)| {
                other.as_str() != document
                    && produced.get(document).is_some_and(|found| !found.is_empty())
            })
            .map(|(other, _)| other.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{ProducedDiagnostics, PublishedDiagnostics};
    use crate::lsp::protocol::messages::LspDiagnostic;
    use crate::lsp::workspace::position::{LspPosition, LspRange};

    fn diagnostic(message: &str) -> LspDiagnostic {
        let origin = LspPosition { line: 0, character: 0 };
        LspDiagnostic {
            range: LspRange { start: origin.clone(), end: origin },
            severity: 1,
            code: Some(crate::diagnostics::DiagnosticCode::UNKNOWN_VERB.as_str().to_owned()),
            source: Some("actus".to_owned()),
            message: message.to_owned(),
            related_information: Vec::new(),
        }
    }

    fn produced(entries: &[(&str, &[&str])]) -> ProducedDiagnostics {
        entries
            .iter()
            .map(|(uri, messages)| {
                ((*uri).to_owned(), messages.iter().map(|m| diagnostic(m)).collect())
            })
            .collect::<BTreeMap<_, _>>()
    }

    /// BUG-0175
    #[test]
    fn a_uri_that_lost_its_diagnostics_is_touched_and_then_shown_empty() {
        let mut published = PublishedDiagnostics::default();
        published.record("b", produced(&[("a", &["x"]), ("b", &[])]));
        let touched = published.record("b", produced(&[("b", &[])]));
        assert_eq!(touched, ["a", "b"]);
        assert!(published.shown("a").is_empty());
    }

    /// BUG-0175
    #[test]
    fn a_uri_is_shown_until_the_last_document_that_produced_it_is_forgotten() {
        let mut published = PublishedDiagnostics::default();
        published.record("b", produced(&[("a", &["x"])]));
        published.record("c", produced(&[("a", &["x", "y"])]));
        assert_eq!(published.shown("a").len(), 2, "the repeated diagnostic is shown once");
        assert_eq!(published.forget("b"), ["a"]);
        assert_eq!(published.shown("a").len(), 2);
        assert_eq!(published.forget("c"), ["a"]);
        assert!(published.shown("a").is_empty());
    }

    /// BUG-0175
    #[test]
    fn dependents_are_the_other_documents_with_a_diagnostic_for_the_uri() {
        let mut published = PublishedDiagnostics::default();
        published.record("b", produced(&[("a", &["x"]), ("b", &[])]));
        published.record("a", produced(&[("a", &["x"])]));
        published.record("c", produced(&[("c", &[])]));
        assert_eq!(published.dependents_of("a"), ["b"]);
    }
}
