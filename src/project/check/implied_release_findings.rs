//! The strict check of the short form of a conditional (ADR-0153, REQ-OWN-0117).

use std::collections::BTreeSet;
use std::path::Path;

use crate::configuration::CompilerConfiguration;
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticPhase};
use crate::modules::AnalyzedPlan;
use crate::semantic::{ImpliedRelease, ReleasePlace};
use crate::session::{CompilationSession, overlay_key};

use super::analysis_unit::analyze_input;
use super::conformance_mode::ConformanceMode;
use super::finding::Finding;
use super::package_sources::production_source_files;
use super::source_findings::file_findings;

/// REQ-OWN-0117: in strict mode, one `E1820` for every `drop` that the analysis wrote for the
/// short form of a conditional (REQ-OWN-0112) in a production file of the package or in the
/// entry file, at the place of the path that still holds the owner. The instances of a generic
/// verb share the statements of the one body that the source writes, so a statement is reported
/// once. Outside strict mode nothing is reported: the short form is accepted.
pub(crate) fn implied_release_findings(
    session: &CompilationSession,
    analyzed: &AnalyzedPlan,
    entry: Option<&Path>,
    configuration: &CompilerConfiguration,
    mode: ConformanceMode,
) -> Vec<Finding> {
    if !mode.is_strict() {
        return Vec::new();
    }
    let checked = production_source_files(Some(session), configuration.source_root())
        .iter()
        .map(|path| overlay_key(path))
        .chain(entry.map(overlay_key))
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    let mut findings = Vec::new();
    let mut releases = analyzed
        .programs
        .iter()
        .flat_map(|program| &program.model.implied_releases)
        .collect::<Vec<_>>();
    // In the order of the source, whatever the order in which the conditionals were joined.
    releases.sort_by_key(|release| (release.at.start, release.at.end));
    for release in releases {
        let diagnostic = Diagnostic::error(
            DiagnosticCode::STRICT_IMPLIED_RELEASE.as_str(),
            release.at,
            implied_release_message(release),
        )
        .with_phase(DiagnosticPhase::Conformance);
        let Some((path, source, diagnostic)) = session.source_map().lock().localize(&diagnostic)
        else {
            continue;
        };
        let place = (overlay_key(&path), diagnostic.span(), diagnostic.message().to_owned());
        if checked.contains(&place.0) && seen.insert(place) {
            findings.extend(file_findings(&path, &source, vec![diagnostic]));
        }
    }
    findings
}

/// REQ-OWN-0117: the findings of [`implied_release_findings`] in the package of `configuration`,
/// analysed from its root file as `actus check` does, for a command that analyses no program of
/// the whole package itself. A package whose root file is missing or not valid has none: its
/// faults are what `actus check` reports.
pub(crate) fn package_release_findings(
    session: &CompilationSession,
    configuration: &CompilerConfiguration,
    mode: ConformanceMode,
) -> Vec<Finding> {
    let entry = configuration.default_entry_path();
    if !mode.is_strict() || !session.source_exists(&entry) {
        return Vec::new();
    }
    analyze_input(configuration, &entry, false, session, &mut Vec::new())
        .map_or_else(Vec::new, |analyzed| {
            implied_release_findings(session, &analyzed, Some(&entry), configuration, mode)
        })
}

/// REQ-OWN-0117: the message names the owner and the conditional, and says what to write at
/// the place that the finding points at, so that the path releases the owner.
fn implied_release_message(release: &ImpliedRelease) -> String {
    let name = &release.name;
    let conditional = release.construct.named();
    let (held, instruction) = match release.place {
        ReleasePlace::EndOfBlock => {
            ("where this block ends", format!("write `drop({name});` at the end of the block"))
        }
        ReleasePlace::BeforeValue => (
            "where this block ends",
            format!("write `drop({name});` directly before the value that the block ends in"),
        ),
        ReleasePlace::NewElse => (
            "on the path that skips the block of this `if`",
            format!("add `else {{ drop({name}); }}` to this `if`"),
        ),
        ReleasePlace::AfterArmExpression => (
            "where this arm ends",
            format!("write the arm as a block that ends with `drop({name});`"),
        ),
        ReleasePlace::BeforeArmValue => (
            "where this arm ends",
            format!("write the arm as a block with `drop({name});` directly before its value"),
        ),
    };
    format!(
        "strict mode: `{name}` is handed over or released on one path of {conditional} and \
         still held {held}; {instruction}"
    )
}
