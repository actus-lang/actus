use crate::cli::terminal_output::errln;
use crate::configuration::{BuildProfile, CompilerConfiguration};

use super::super::conformance::{ConformanceMode, parse_strict_option};
use super::super::input::parse_profile_option;
use super::super::reporting::ExplainHint;
use crate::session::CompilationSession;

use super::failure::TestFailure;
use super::{collection, execution, file_selection, layout};

#[derive(Clone)]
pub(in crate::cli) struct TestOptions {
    pub(super) mode: ConformanceMode,
    pub(super) filter: Option<String>,
    pub(super) module: Option<String>,
    pub(super) file: Option<String>,
    pub(super) exact: bool,
    pub(super) list: bool,
    pub(super) test_threads: usize,
    /// The profile of `--release` or `--profile`; `None` keeps the profile
    /// of the configuration, `debug` unless the manifest says otherwise.
    pub(super) profile: Option<BuildProfile>,
    /// `--offline`: no registry package is downloaded.
    pub(super) offline: bool,
}

pub(in crate::cli) fn test_command(arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_test_options(arguments) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let hint = ExplainHint::default();
    let status = run_test_command(&options, &hint);
    // After the summary line of a run, or alone when the run never started.
    hint.print_if_failed(status);
    status
}

fn run_test_command(options: &TestOptions, hint: &ExplainHint) -> i32 {
    let configuration = match load_test_configuration(options.mode, options.offline, hint) {
        Ok(configuration) => match options.profile {
            Some(profile) => configuration.with_profile(profile),
            None => configuration,
        },
        Err(error) => {
            errln!("{error}");
            return 1;
        }
    };
    // One session for the complete test run (ADR-0109): layout discovery and
    // every collection worker share source provenance and parse results.
    let session = CompilationSession::new();
    let (directories, options) =
        match discover_test_directories(hint, &configuration, options, &session) {
            Ok(discovered) => discovered,
            Err(status) => return status,
        };
    let tests =
        match collection::collect_tests(hint, directories, &configuration, &options, &session) {
            Ok(tests) => tests,
            Err(error) => {
                report_failure(&error, hint);
                return 1;
            }
        };
    execution::run_tests(hint, tests, &configuration, &options)
}

/// The test directories of the project and the options with `--file` checked
/// against their files, or the exit status after the failure is printed: 1
/// for a project whose tests cannot be found, 2 for a `--file` that selects
/// no test file (REQ-CLI-0032).
fn discover_test_directories(
    hint: &ExplainHint,
    configuration: &CompilerConfiguration,
    options: &TestOptions,
    session: &CompilationSession,
) -> Result<(Vec<layout::TestDirectory>, TestOptions), i32> {
    let directories = layout::discover_test_directories(hint, configuration, options, session)
        .map_err(|error| {
            report_failure(&error, hint);
            1
        })?;
    let options = file_selection::select_test_file(options, configuration, &directories).map_err(
        |error| {
            errln!("error: {error}");
            2
        },
    )?;
    Ok((directories, options))
}

fn parse_test_options(mut arguments: impl Iterator<Item = String>) -> Result<TestOptions, String> {
    let mut mode = ConformanceMode::Standard;
    let mut filter = None;
    let mut module = None;
    let mut file = None;
    let mut exact = false;
    let mut list = false;
    let mut test_threads = default_test_threads();
    let mut profile = None;
    let mut offline = false;
    while let Some(argument) = arguments.next() {
        if parse_profile_option(&argument, &mut arguments, &mut profile)?
            || crate::cli::input::parse_offline_option(&argument, &mut offline)?
        {
            continue;
        }
        if argument == "--exact" {
            exact = true;
        } else if argument == "--list" {
            list = true;
        } else if argument == "--test-threads" {
            test_threads = parse_test_threads(&next_test_value(&mut arguments, "--test-threads")?)?;
        } else if let Some(value) = argument.strip_prefix("--test-threads=") {
            test_threads =
                parse_test_threads(non_empty_test_value(value, "--test-threads")?.as_str())?;
        } else if argument == "--module" {
            module = Some(next_test_value(&mut arguments, "--module")?);
        } else if let Some(value) = argument.strip_prefix("--module=") {
            module = Some(non_empty_test_value(value, "--module")?);
        } else if argument == "--file" {
            file = Some(next_test_value(&mut arguments, "--file")?);
        } else if let Some(value) = argument.strip_prefix("--file=") {
            file = Some(non_empty_test_value(value, "--file")?);
        } else if argument.starts_with('-') {
            match parse_strict_option(&argument, &mut mode) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(crate::cli::input::argument_error("test", &argument));
                }
                Err(error) => return Err(error),
            }
        } else if filter.replace(argument).is_some() {
            return Err("`actus test` accepts only one positional filter".to_owned());
        }
    }
    Ok(TestOptions { mode, filter, module, file, exact, list, test_threads, profile, offline })
}

fn default_test_threads() -> usize {
    std::thread::available_parallelism().map(usize::from).unwrap_or(1)
}

fn parse_test_threads(value: &str) -> Result<usize, String> {
    let threads = value
        .parse::<usize>()
        .map_err(|_| "`--test-threads` must be a positive integer".to_owned())?;
    if threads == 0 {
        return Err("`--test-threads` must be a positive integer".to_owned());
    }
    Ok(threads)
}

fn next_test_value(
    arguments: &mut impl Iterator<Item = String>,
    option: &str,
) -> Result<String, String> {
    let value = arguments.next().ok_or_else(|| format!("missing value for `{option}`"))?;
    non_empty_test_value(&value, option)
}

fn non_empty_test_value(value: &str, option: &str) -> Result<String, String> {
    if value.is_empty() { Err(format!("empty value for `{option}`")) } else { Ok(value.to_owned()) }
}

/// The error is the complete line to print; its code is recorded in `hint`.
fn load_test_configuration(
    mode: ConformanceMode,
    offline: bool,
    hint: &ExplainHint,
) -> Result<CompilerConfiguration, String> {
    let policy = crate::cli::load_policy::require(offline);
    if mode.is_strict() {
        CompilerConfiguration::from_current_manifest_strict_with_lockfile_policy(&policy).map_err(
            |error| {
                hint.note_code(error.diagnostic().code());
                error.to_string()
            },
        )
    } else {
        CompilerConfiguration::from_current_manifest_with_lockfile_policy(&policy).map_err(
            |error| {
                hint.note_code(error.finding().diagnostic().code());
                error.report()
            },
        )
    }
}

/// Prints a failure of the test run before its summary, and records its code.
/// A failure that renders a diagnostic is printed as `actus check` prints that
/// diagnostic, once and with nothing in front of it; any other failure is an
/// `error:` line.
///
/// REQ-CLI-0031
fn report_failure(error: &TestFailure, hint: &ExplainHint) {
    match error.code() {
        Some(code) => {
            hint.note_code(code);
            errln!("{error}");
        }
        None => errln!("error: {error}"),
    }
}
