//! The package a document belongs to: its analysis, and where the findings of
//! a failed package are placed.

mod analysis;
mod failure;

pub(super) use analysis::same_file;
pub(in crate::lsp) use analysis::{PackageAnalysis, analyze_package};
pub(super) use failure::{FailureContext, ForeignDiagnostics, PlacedFailure, place_findings};
