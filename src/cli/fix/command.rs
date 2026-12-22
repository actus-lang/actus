use crate::cli::terminal_output::{errln, outln};
use crate::project::fix::{FixOutcome, FixRequest, run_project_fix};

use super::report::print_human_report;
use crate::cli::conformance::{ConformanceMode, parse_strict_option};
use crate::cli::output_format::{OutputFormat, parse_format_option};
use crate::cli::reporting::ExplainHint;

/// `actus fix` (REQ-CLI-0001, REQ-CLI-0006): applies the safe fixes of the
/// program the way `actus check` with the same arguments checks it, and exits
/// `0` when no diagnostic remains, `1` otherwise, `2` for a usage error. A
/// failed human report ends its diagnostics with the `actus explain` hint; the
/// JSON document never gets one.
pub(in crate::cli) fn fix_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_fix_options(&mut arguments) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let outcome = run_project_fix(&FixRequest {
        input: options.input,
        mode: options.mode,
        dry_run: options.dry_run,
        policy: crate::cli::load_policy::require(false),
    });
    match options.format {
        OutputFormat::Human => print_human_report(&outcome, &ExplainHint::default()),
        OutputFormat::Json if !print_document(&outcome) => return 1,
        OutputFormat::Json => {}
    }
    outcome.status()
}

/// Writes the one JSON document of the fix: nothing else is written on either
/// stream (REQ-CLI-0007). False when the document cannot be serialized.
fn print_document(outcome: &FixOutcome) -> bool {
    match serde_json::to_string_pretty(&outcome.document()) {
        Ok(text) => {
            outln!("{text}");
            true
        }
        Err(error) => {
            errln!("error: cannot serialize the fix document: {error}");
            false
        }
    }
}

struct FixOptions {
    input: Option<String>,
    mode: ConformanceMode,
    format: OutputFormat,
    dry_run: bool,
}

fn parse_fix_options(mut arguments: impl Iterator<Item = String>) -> Result<FixOptions, String> {
    let mut input = None;
    let mut mode = ConformanceMode::Standard;
    let mut format = None;
    let mut dry_run = false;
    while let Some(argument) = arguments.next() {
        if parse_strict_option(&argument, &mut mode)?
            || parse_format_option(&argument, &mut arguments, &mut format)?
        {
            continue;
        }
        if argument == "--dry-run" {
            if std::mem::replace(&mut dry_run, true) {
                return Err("duplicate `--dry-run` option".to_owned());
            }
            continue;
        }
        if input.is_none() && !argument.starts_with('-') {
            input = Some(argument);
            continue;
        }
        return Err(crate::cli::input::argument_error("fix", &argument));
    }
    Ok(FixOptions { input, mode, format: format.unwrap_or_default(), dry_run })
}
