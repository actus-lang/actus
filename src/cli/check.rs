use std::io::Read;
use std::path::PathBuf;

use crate::cli::terminal_output::{errln, outln};
use crate::project::check::{CheckOutcome, CheckRequest, SourceOverlay, run_project_check};

use super::conformance::{ConformanceMode, parse_strict_option};
use super::output_format::{OutputFormat, parse_format_option};
use super::reporting::{ExplainHint, TerminalSink};

/// `actus check`: a failed human report ends with the `actus explain` hint.
/// The JSON document records no code, so it never gets one.
pub(super) fn check_command(arguments: impl Iterator<Item = String>) -> i32 {
    let hint = ExplainHint::default();
    let status = run_check(arguments, &hint);
    hint.print_if_failed(status);
    status
}

/// The check of `actus watch`, which prints no hint (it is not in ADR-0123).
pub(super) fn check_without_hint(arguments: impl Iterator<Item = String>) -> i32 {
    run_check(arguments, &ExplainHint::default())
}

fn run_check(mut arguments: impl Iterator<Item = String>, hint: &ExplainHint) -> i32 {
    let options = match parse_check_options(&mut arguments) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let outcome = run_project_check(&check_request(&options));
    match options.format {
        OutputFormat::Human => print_outcome(&outcome, hint),
        OutputFormat::Json if !print_document(&outcome) => return 1,
        OutputFormat::Json => {}
    }
    outcome.status
}

/// The request of the options: the path of `--stdin-path` is the input when
/// no positional input is given, and standard input is its overlay.
fn check_request(options: &CheckOptions) -> CheckRequest {
    let overlays = options.stdin_path.iter().map(|path| stdin_overlay(path)).collect();
    CheckRequest {
        input: options.input.clone().or_else(|| options.stdin_path.clone()),
        mode: options.mode,
        overlays,
        policy: super::load_policy::require(options.offline),
    }
}

/// Standard input as the text of `path`. Standard input that is not UTF-8 is
/// a read failure of that file.
fn stdin_overlay(path: &str) -> SourceOverlay {
    let mut bytes = Vec::new();
    let content = std::io::stdin().lock().read_to_end(&mut bytes).and_then(|_| {
        String::from_utf8(bytes).map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "stream did not contain valid UTF-8",
            )
        })
    });
    SourceOverlay { path: PathBuf::from(path), content }
}

/// Prints each finding on stderr and, when the check succeeded, the success
/// line on stdout.
fn print_outcome(outcome: &CheckOutcome, hint: &ExplainHint) {
    let mut sink = TerminalSink::new(hint);
    for finding in &outcome.findings {
        sink.report(finding);
    }
    if outcome.success() {
        let strict = if outcome.strict { " (strict)" } else { "" };
        outln!("checked `{}` successfully{strict}", outcome.input);
    }
}

/// Writes the one JSON document of the check: nothing else is written on
/// either stream (ADR-0127). False when the document cannot be serialized.
fn print_document(outcome: &CheckOutcome) -> bool {
    match serde_json::to_string_pretty(&outcome.document()) {
        Ok(text) => {
            outln!("{text}");
            true
        }
        Err(error) => {
            errln!("error: cannot serialize the check document: {error}");
            false
        }
    }
}

struct CheckOptions {
    input: Option<String>,
    stdin_path: Option<String>,
    mode: ConformanceMode,
    format: OutputFormat,
    offline: bool,
}

fn parse_check_options(
    mut arguments: impl Iterator<Item = String>,
) -> Result<CheckOptions, String> {
    let mut input = None;
    let mut stdin_path = None;
    let mut mode = ConformanceMode::Standard;
    let mut format = None;
    let mut offline = false;
    while let Some(argument) = arguments.next() {
        if parse_strict_option(&argument, &mut mode)?
            || super::input::parse_offline_option(&argument, &mut offline)?
            || parse_format_option(&argument, &mut arguments, &mut format)?
            || parse_stdin_path_option(&argument, &mut arguments, &mut stdin_path)?
        {
            continue;
        }
        if input.is_none() && !argument.starts_with('-') {
            input = Some(argument);
            continue;
        }
        return Err(super::input::argument_error("check", &argument));
    }
    Ok(CheckOptions { input, stdin_path, mode, format: format.unwrap_or_default(), offline })
}

/// Parses `--stdin-path <path>`: the path whose text is standard input. The
/// value is the next argument; a missing value or a second option is an error.
fn parse_stdin_path_option(
    argument: &str,
    arguments: &mut impl Iterator<Item = String>,
    stdin_path: &mut Option<String>,
) -> Result<bool, String> {
    if argument != "--stdin-path" {
        return Ok(false);
    }
    let path = arguments.next().ok_or_else(|| "missing value after `--stdin-path`".to_owned())?;
    if stdin_path.replace(path).is_some() {
        return Err("duplicate `--stdin-path` option".to_owned());
    }
    Ok(true)
}
