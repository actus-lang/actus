//! The project check, independent of any front end.
//!
//! `actus check` and `actus mcp` run one analysis: they build a
//! [`CheckRequest`] (the input, the strict mode and the unsaved files as
//! source overlays), call [`run_project_check`] and get a [`CheckOutcome`]
//! with the findings in the order a terminal prints them. How the outcome is
//! shown is the front end's concern: the command line renders findings with
//! color and prints the success line, and [`CheckOutcome::document`] builds the
//! JSON `check` document of ADR-0127 for machines.
//!
//! This module reads the configuration, the compilation session, the module
//! plan and the strict package checks. It never prints, never reads standard
//! input, and depends on neither `cli`, `lsp` nor `mcp`.

mod analysis_unit;
mod binding_lookup;
mod configuration_input;
mod conformance_mode;
mod document;
mod document_analysis;
mod entry_file;
mod facts;
mod finding;
mod implied_release_findings;
mod module_failure;
mod open_sources;
mod package_sources;
mod request;
mod run;
mod signature_lookup;
mod source_findings;
mod source_roots;

#[cfg(test)]
mod tests;

pub(crate) use binding_lookup::{BindingLookupError, BindingReport, StateChange};
pub(crate) use configuration_input::{
    configuration_finding_for_input, entry_path, reject_production_tests,
};
pub(crate) use conformance_mode::ConformanceMode;
pub(crate) use document_analysis::{DocumentPackage, analyze_document_package};
pub(crate) use entry_file::project_entry;
pub(crate) use facts::{
    FactsRequest, FileFacts, ProjectFacts, collect_files, document_file_facts, run_project_facts,
};
pub(crate) use finding::{Finding, FindingOrigin};
pub(crate) use implied_release_findings::{implied_release_findings, package_release_findings};
pub(crate) use module_failure::{file_failure_finding, module_failure_finding};
pub(crate) use open_sources::OpenSources;
pub(crate) use package_sources::{package_source_findings, source_limit_findings};
pub(crate) use request::{CheckOutcome, CheckRequest, SourceOverlay};
pub(crate) use run::run_project_check;
pub(crate) use signature_lookup::{
    FoundVerb, SignatureRequest, VerbSignature, run_project_signatures,
};
pub(crate) use source_findings::{file_findings, frontend_findings, unlocated_finding};
pub(crate) use source_roots::ProjectSourceRoots;
