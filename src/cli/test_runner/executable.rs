//! Building the executable of one build unit: the frontend, code generation,
//! object emission and linking of a test directory's program with its
//! generated entry (ADR-0121).

use std::fs;
use std::path::{Path, PathBuf};

use crate::codegen::link_objects;
use crate::configuration::{CompilerConfiguration, EntryContract};
use crate::diagnostics::semantic_diagnostic;
use crate::scratch::{ScratchDirectory, remove_tree};

use super::collection::{DiscoveredTest, TestGroup};
use super::dispatcher::append_entry;
use super::failure::TestFailure;

const KEEP_ARTIFACTS_ENV: &str = "ACTUS_TEST_KEEP_ARTIFACTS";

/// A linked test executable. `directory` holds it and the working directories
/// of the tests that run it, and goes with the last of them; `owner` is absent
/// when artifacts are kept.
///
/// REQ-CLI-0035
pub(super) struct TestExecutable {
    directory: PathBuf,
    owner: Option<ScratchDirectory>,
    pub(super) executable: PathBuf,
}

fn keep_artifacts() -> bool {
    std::env::var(KEEP_ARTIFACTS_ENV).as_deref() == Ok("1")
}

/// Compiles the program of `group` with the entry of `tests` to one object:
/// the frontend checks, code generation and object emission. The entry is
/// added to a copy of the group's program, so the group stays reusable.
fn emit_unit_object(
    group: &TestGroup,
    tests: &[(usize, &DiscoveredTest)],
    dispatch: bool,
    configuration: &CompilerConfiguration,
) -> Result<Vec<u8>, TestFailure> {
    let diagnostic =
        |diagnostic: crate::diagnostics::Diagnostic| group.failure(tests[0].1, &diagnostic);
    let mut program = group.program.clone();
    append_entry(&mut program, tests, dispatch)?;
    let plan = group.compilation_plan.with_caller_program(program);
    let caller =
        crate::semantic::filter_program_for_target_checked(plan.caller(), configuration.target())
            .map_err(|error| diagnostic(semantic_diagnostic(&error)))?;
    crate::semantic::analyze_resolved(&caller)
        .map_err(|error| diagnostic(semantic_diagnostic(&error)))?;
    crate::modules::validate_compilation_plan(
        &plan,
        configuration.target(),
        configuration.native_backend().backend().name(),
    )
    .map_err(|error| diagnostic(crate::diagnostics::module_diagnostic(&error)))?;
    // A hosted test executable reports a failed runtime check with its source
    // location, as `actus build` does (ADR-0117); freestanding tests trap.
    let check_locations = matches!(configuration.entry_contract(), EntryContract::Hosted)
        .then_some(&group.source_map);
    crate::cli::build::emit_object(&plan, "main", configuration, check_locations)
        .map(|object| object.bytes)
        .map_err(|error| error.to_string().into())
}

/// Builds the executable that runs `tests` of `group`; each test is paired with
/// the index that selects it. `dispatch` is false for a single test that needs
/// no selection (freestanding targets). A failure carries the rendered diagnostic.
pub(super) fn build_executable(
    group: &TestGroup,
    tests: &[(usize, &DiscoveredTest)],
    dispatch: bool,
    configuration: &CompilerConfiguration,
) -> Result<TestExecutable, TestFailure> {
    let object = emit_unit_object(group, tests, dispatch, configuration)?;
    let scratch = ScratchDirectory::new("actus-test")
        .map_err(|error| format!("cannot create test working directory: {error}"))?;
    let (directory, owner) =
        if keep_artifacts() { (scratch.keep(), None) } else { (scratch.to_owned(), Some(scratch)) };
    let executable = directory.join("test.bin");
    let object_path = executable.with_extension("o");
    fs::write(&object_path, &object)
        .map_err(|error| format!("cannot write test object: {error}"))?;
    link_objects(&[object_path.as_path()], &executable, configuration)
        .map_err(|error| error.report().unwrap_or_else(|| error.to_string()))?;
    Ok(TestExecutable { directory, owner, executable })
}

impl TestExecutable {
    /// A fresh, empty working directory for the test at `position`.
    pub(super) fn working_directory(&self, position: usize) -> Result<PathBuf, String> {
        let directory = self.directory.join(format!("run-{position}"));
        fs::create_dir(&directory)
            .map_err(|error| format!("cannot create test working directory: {error}"))?;
        Ok(directory)
    }

    /// Removes the working directory of a test unless artifacts are kept.
    pub(super) fn remove_working_directory(&self, path: &Path) -> Result<(), String> {
        if self.owner.is_none() {
            return Ok(());
        }
        remove_tree(path).map_err(|error| cannot_remove(path, &error))
    }

    /// Removes the executable and what its tests left, unless artifacts are kept.
    pub(super) fn remove(self) -> Result<(), String> {
        let Some(owner) = self.owner else { return Ok(()) };
        owner.remove().map_err(|error| cannot_remove(&self.directory, &error))
    }
}

fn cannot_remove(path: &Path, error: &std::io::Error) -> String {
    format!("cannot clean up test directory `{}`: {error}", path.display())
}
