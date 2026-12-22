use std::path::Path;

use crate::configuration::{BackendKind, BuildProfile};
use crate::configuration::{CompilerConfiguration, LoadPolicy};
use crate::project::check::configuration_finding_for_input;

use super::conformance::ConformanceMode;
use super::reporting::{ExplainHint, render_finding};

pub(super) fn configuration_for_input(
    hint: &ExplainHint,
    input: Option<&str>,
    policy: &LoadPolicy,
) -> Result<CompilerConfiguration, String> {
    configuration_for_input_with_mode(hint, input, ConformanceMode::Standard, policy)
}

/// Loads the configuration for the project of `input`, or of the current
/// directory. The error is the complete line to print.
pub(super) fn configuration_for_input_with_mode(
    hint: &ExplainHint,
    input: Option<&str>,
    mode: ConformanceMode,
    policy: &LoadPolicy,
) -> Result<CompilerConfiguration, String> {
    configuration_finding_for_input(input, mode, policy).map_err(|finding| {
        hint.note_code(finding.code());
        render_finding(&finding, false)
    })
}

pub(super) use crate::project::check::entry_path;

/// Prints the refusal of `actus run` or `actus build` (`action`) on a library
/// package and returns true; false for a program.
///
/// REQ-PKG-0061, REQ-PKG-0065
pub(super) fn refuse_library(
    hint: &ExplainHint,
    configuration: &CompilerConfiguration,
    action: &str,
) -> bool {
    let Some(error) = configuration.library_refusal(action) else { return false };
    hint.note_code(error.code());
    crate::cli::terminal_output::errln!("{}", error.report());
    true
}

pub(super) fn source_path(path: &Path) -> String {
    path.display().to_string()
}

/// True for an argument that looks like an option (`-x`, `--name`); a lone `-` is not.
pub(super) fn is_option_like(argument: &str) -> bool {
    argument.len() > 1 && argument.starts_with('-')
}

/// Error text for an argument a subcommand does not accept. Option-like arguments name the
/// option and the subcommand; `--strict` also points at the commands that support it.
pub(in crate::cli) fn argument_error(command: &str, argument: &str) -> String {
    if !is_option_like(argument) {
        return format!("unexpected argument `{argument}` for `actus {command}`");
    }
    let hint = if argument == "--strict" {
        "; `--strict` is an option of `actus check`, `actus build`, `actus test` and `actus conformance`"
    } else {
        ""
    };
    format!("unknown option `{argument}` for `actus {command}`{hint}")
}

pub(super) fn parse_backend(name: &str) -> Result<BackendKind, String> {
    match name {
        "cranelift" => Ok(BackendKind::Cranelift),
        "llvm" => Ok(BackendKind::Llvm),
        _ => Err(format!("unsupported backend `{name}`; expected `cranelift` or `llvm`")),
    }
}

/// Parses `--release` and `--profile <name>` for the commands that build
/// (ADR-0114, ADR-0122). Returns whether `argument` was a profile option; a
/// second profile option, a missing value or an unknown name is an error.
pub(super) fn parse_profile_option(
    argument: &str,
    arguments: &mut impl Iterator<Item = String>,
    profile: &mut Option<BuildProfile>,
) -> Result<bool, String> {
    let selected = match argument {
        "--release" => BuildProfile::Release,
        "--profile" => {
            let name =
                arguments.next().ok_or_else(|| "missing value after `--profile`".to_owned())?;
            BuildProfile::from_name(&name)?
        }
        _ => return Ok(false),
    };
    if profile.replace(selected).is_some() {
        return Err("duplicate or conflicting profile option".to_owned());
    }
    Ok(true)
}

pub(super) use crate::project::check::reject_production_tests;

/// Reads `--offline`: no registry is read over the network and no archive is
/// downloaded. `Ok(true)` when `argument` was the option; a second one is an
/// error.
///
/// REQ-PKG-0045
pub(super) fn parse_offline_option(argument: &str, offline: &mut bool) -> Result<bool, String> {
    if argument != "--offline" {
        return Ok(false);
    }
    if *offline {
        return Err("duplicate `--offline` option".to_owned());
    }
    *offline = true;
    Ok(true)
}
