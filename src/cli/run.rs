use crate::cli::terminal_output::errln;
use std::path::Path;
use std::process::{Command, ExitStatus};

use super::build::{EmitKind, build_file_quiet};
use super::reporting::ExplainHint;
use crate::configuration::{BackendKind, BuildProfile, CompilerConfiguration};
use crate::scratch::{ScratchDirectory, end_line, ended_as, stand_in_for};

struct RunOptions {
    input: Option<String>,
    profile: Option<BuildProfile>,
    backend: Option<BackendKind>,
    offline: bool,
    program_arguments: Vec<String>,
}

/// `actus run` (REQ-PKG-0061): a library package has no entry verb, so it is
/// refused before anything is built. The command ends as the program did (REQ-CLI-0038).
pub(super) fn run_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_run_options(&mut arguments) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let hint = ExplainHint::default();
    let configuration = match run_configuration(&options, &hint) {
        Ok(configuration) => configuration,
        Err(status) => return status,
    };
    let input = super::input::entry_path(&configuration, options.input.as_deref());
    let input = super::input::source_path(&input);
    let ended = in_scratch(|program| {
        if build_file_quiet(&input, Some(program), EmitKind::Executable, &configuration, &hint) != 0
        {
            return Ok(None);
        }
        let status = stand_in_for(Command::new(program).args(&options.program_arguments));
        status.map(Some).map_err(|error| format!("cannot run `{}`: {error}", program.display()))
    });
    match ended {
        Ok(Some(status)) => {
            errln!("{}", end_line(status));
            ended_as(status)
        }
        // The hint follows a failed build only: the program's own failure has no code.
        Ok(None) => {
            hint.print_if_failed(1);
            1
        }
        Err(error) => {
            errln!("error: {error}");
            1
        }
    }
}

/// Gives `action` the path of a program in a directory that is gone when it returns, with the
/// program and everything that the build wrote beside it.
///
/// REQ-CLI-0035
fn in_scratch(
    action: impl FnOnce(&Path) -> Result<Option<ExitStatus>, String>,
) -> Result<Option<ExitStatus>, String> {
    let scratch = ScratchDirectory::new("actus-run").map_err(|error| error.to_string())?;
    action(&scratch.join("program"))
}

/// The configuration of the project with the profile and backend of the
/// options. The error is the exit status, after the message was printed.
fn run_configuration(
    options: &RunOptions,
    hint: &ExplainHint,
) -> Result<CompilerConfiguration, i32> {
    let configuration = match super::input::configuration_for_input(
        hint,
        options.input.as_deref(),
        &super::load_policy::require(options.offline),
    ) {
        Ok(configuration) => configuration,
        Err(error) => {
            errln!("{error}");
            hint.print_if_failed(1);
            return Err(1);
        }
    };
    if super::input::refuse_library(hint, &configuration, "run") {
        hint.print_if_failed(1);
        return Err(1);
    }
    let configuration = match options.profile {
        Some(profile) => configuration.with_profile(profile),
        None => configuration,
    };
    match options.backend {
        Some(backend) => configuration.with_backend(backend).map_err(|error| {
            errln!("error: {error}");
            1
        }),
        None => Ok(configuration),
    }
}

fn parse_run_options(arguments: &mut impl Iterator<Item = String>) -> Result<RunOptions, String> {
    let mut input = None;
    let mut profile = None;
    let mut backend = None;
    let mut offline = false;
    let mut program_arguments = Vec::new();
    while let Some(argument) = arguments.next() {
        if argument == "--" {
            program_arguments.extend(arguments);
            break;
        }
        if super::input::parse_profile_option(&argument, arguments, &mut profile)? {
            continue;
        }
        match argument.as_str() {
            "--offline" => {
                super::input::parse_offline_option(&argument, &mut offline)?;
            }
            "--backend" => {
                let name =
                    arguments.next().ok_or_else(|| "missing value after `--backend`".to_owned())?;
                if backend.is_some() {
                    return Err("duplicate backend option".to_owned());
                }
                backend = Some(super::input::parse_backend(&name)?);
            }
            _ if input.is_none() && !super::input::is_option_like(&argument) => {
                input = Some(argument)
            }
            _ => return Err(super::input::argument_error("run", &argument)),
        }
    }
    Ok(RunOptions { input, profile, backend, offline, program_arguments })
}
