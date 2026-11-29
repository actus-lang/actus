//! The semantic facts of a whole package, one entry per source file.
#![cfg_attr(not(test), expect(dead_code, reason = "the agent server is the first caller"))]

use std::path::PathBuf;

use crate::modules::{AnalyzedPlan, AnalyzedProgram};
use crate::semantic::SemanticFacts;
use crate::session::CompilationSession;
use crate::target::TargetSpec;

use super::conformance_mode::ConformanceMode;
use super::finding::Finding;
use super::program_check::analyze_input;
use super::request::{CheckOutcome, SourceOverlay};
use super::run::load_project;

/// What to read the facts of. Like a check, it reads the project from disk
/// except for the files named by `overlays`, and writes nothing.
#[derive(Debug)]
pub(crate) struct FactsRequest {
    /// The file or project directory; `None` is the project of the current
    /// directory.
    pub(crate) input: Option<String>,
    pub(crate) overlays: Vec<SourceOverlay>,
}

/// The semantic facts of every source file of a package that analyzed
/// without error.
#[derive(Debug)]
pub(crate) struct ProjectFacts {
    /// One entry per file that has at least one fact, the entry file first,
    /// then the files of the imported modules in the order the plan lists them.
    pub(crate) files: Vec<FileFacts>,
}

/// The facts that lie in one source file.
#[derive(Debug)]
pub(crate) struct FileFacts {
    /// The path the compilation session read the file under.
    pub(crate) path: PathBuf,
    /// The text of the file as analyzed: the overlay when the request has one
    /// for it. Every span of `facts` is a byte range of this text.
    pub(crate) source: String,
    /// The facts of the file. `BindingFact::index` and the binding indices of
    /// `cleanup` refer to one analysis, the one that analyzed the file's own
    /// declarations; they are not comparable between files.
    pub(crate) facts: SemanticFacts,
}

/// Loads the project of `request` exactly as a check does (the configuration
/// under the `Require` lockfile policy, the entry file, the session with the
/// overlays, the module plan and its validation) and collects the facts of
/// the validated plan, file by file. A project that cannot be loaded or
/// analyzed gives the outcome a check would report, with its findings, and no
/// facts.
pub(crate) fn run_project_facts(request: &FactsRequest) -> Result<ProjectFacts, CheckOutcome> {
    let mut findings = Vec::new();
    let explicit_input = request.input.as_deref();
    let project = match load_project(
        explicit_input,
        ConformanceMode::Standard,
        &request.overlays,
        &mut findings,
    ) {
        Ok(project) => project,
        Err(input) => return Err(failed(input, findings)),
    };
    let analyzed = analyze_input(
        &project.configuration,
        &project.input_path,
        explicit_input.is_some(),
        &project.session,
        &mut findings,
    );
    match analyzed {
        Some(analyzed) => {
            Ok(collect_files(&analyzed, &project.session, project.configuration.target()))
        }
        None => Err(failed(project.input_path.display().to_string(), findings)),
    }
}

fn failed(input: String, findings: Vec<Finding>) -> CheckOutcome {
    CheckOutcome { status: 1, input, strict: false, findings }
}

/// A file found in the programs of a plan, keyed by where it starts in the
/// session's offsets: two revisions of one path never share a start.
struct FileEntry {
    start: usize,
    file: FileFacts,
}

fn collect_files(
    analyzed: &AnalyzedPlan,
    session: &CompilationSession,
    target: &TargetSpec,
) -> ProjectFacts {
    let mut entries: Vec<FileEntry> = Vec::new();
    for program in &analyzed.programs {
        for entry in split_program(program, session, target) {
            // Imported units repeat declarations of other modules without
            // analyzing them in full: a file belongs to the program that
            // recorded the most facts for it, the earliest on a tie.
            match entries.iter_mut().find(|known| known.start == entry.start) {
                Some(known) if fact_count(&entry.file.facts) > fact_count(&known.file.facts) => {
                    *known = entry;
                }
                Some(_) => {}
                None => entries.push(entry),
            }
        }
    }
    ProjectFacts { files: entries.into_iter().map(|entry| entry.file).collect() }
}

/// The facts of one analyzed program, split over the files they lie in with
/// file-local spans.
fn split_program(
    program: &AnalyzedProgram,
    session: &CompilationSession,
    target: &TargetSpec,
) -> Vec<FileEntry> {
    let facts =
        SemanticFacts::from_analysis(&program.written, &program.targeted, &program.model, target);
    let map = session.source_map().lock();
    let located = |span: crate::lexer::SourceSpan| {
        map.file_containing(span.start).map(|(_, start, _)| (start, start))
    };
    facts
        .split_by_file(located)
        .into_iter()
        .filter_map(|(start, facts)| {
            let (path, _, source) = map.file_containing(start)?;
            Some(FileEntry {
                start,
                file: FileFacts { path: path.to_path_buf(), source: source.to_owned(), facts },
            })
        })
        .collect()
}

fn fact_count(facts: &SemanticFacts) -> usize {
    facts.bindings.len()
        + facts.argument_roles.len()
        + facts.borrows.len()
        + facts.loans.len()
        + facts.cleanup.len()
        + facts.literals.len()
        + facts.conditionals.len()
        + facts.packs.len()
        + facts.serializations.len()
        + facts.declarations.len()
}
