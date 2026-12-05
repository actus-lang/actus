use crate::cli::terminal_output::errln;
use std::path::Path;

use crate::configuration::{BackendKind, BuildProfile, CompilerConfiguration};

use super::super::conformance::{ConformanceMode, parse_strict_option};
use super::super::reporting::ExplainHint;
use super::emission::build_file_with_mode;

#[derive(Clone, Copy)]
pub(crate) enum EmitKind {
    Object,
    Executable,
}

struct BuildOptions {
    input: Option<String>,
    output: Option<String>,
    emit: EmitKind,
    profile: Option<BuildProfile>,
    backend: Option<BackendKind>,
    mode: ConformanceMode,
    offline: bool,
}

pub(crate) fn build_command(arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_build_options(arguments) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let hint = ExplainHint::default();
    let status = build_with_options(&options, &hint);
    hint.print_if_failed(status);
    status
}

fn build_with_options(options: &BuildOptions, hint: &ExplainHint) -> i32 {
    let input_configuration = match configured_build(options, hint) {
        Ok(configuration) => configuration,
        Err(error) => {
            errln!("{error}");
            return 1;
        }
    };
    let input = build_input(options, &input_configuration);
    build_file_with_mode(
        &input,
        options.output.as_deref().map(Path::new),
        options.emit,
        &input_configuration,
        options.mode,
        hint,
    )
}

fn configured_build(
    options: &BuildOptions,
    hint: &ExplainHint,
) -> Result<CompilerConfiguration, String> {
    let configuration =
        configuration_for_build(hint, options.input.as_deref(), options.mode, options.offline)?;
    let configuration = options.profile.map_or_else(
        || configuration.clone(),
        |profile| configuration.clone().with_profile(profile),
    );
    match options.backend {
        Some(backend) => {
            configuration.with_backend(backend).map_err(|error| format!("error: {error}"))
        }
        None => Ok(configuration),
    }
}

fn build_input(options: &BuildOptions, configuration: &CompilerConfiguration) -> String {
    options
        .input
        .clone()
        .unwrap_or_else(|| configuration.default_entry_path().display().to_string())
}

/// The error is the complete line to print.
fn configuration_for_build(
    hint: &ExplainHint,
    input: Option<&str>,
    mode: ConformanceMode,
    offline: bool,
) -> Result<CompilerConfiguration, String> {
    let configuration = super::super::input::configuration_for_input_with_mode(
        hint,
        input,
        mode,
        &crate::cli::load_policy::require(offline),
    )?;
    if input.is_none() && !configuration.has_manifest() {
        return Err("error: cannot discover Actus.toml from the current directory".to_owned());
    }
    Ok(configuration)
}

fn parse_build_options(
    mut arguments: impl Iterator<Item = String>,
) -> Result<BuildOptions, String> {
    let mut options = BuildOptions {
        input: None,
        output: None,
        emit: EmitKind::Object,
        profile: None,
        backend: None,
        mode: ConformanceMode::Standard,
        offline: false,
    };
    while let Some(argument) = arguments.next() {
        parse_build_argument(argument, &mut arguments, &mut options)?;
    }
    Ok(options)
}

fn parse_build_argument(
    argument: String,
    arguments: &mut impl Iterator<Item = String>,
    options: &mut BuildOptions,
) -> Result<(), String> {
    if super::super::input::parse_profile_option(&argument, arguments, &mut options.profile)? {
        return Ok(());
    }
    match argument.as_str() {
        "--strict" => parse_strict_option(&argument, &mut options.mode).map(|_| ())?,
        "--offline" => {
            super::super::input::parse_offline_option(&argument, &mut options.offline)?;
        }
        "--backend" => {
            let backend =
                arguments.next().ok_or_else(|| "missing value after `--backend`".to_owned())?;
            set_backend(options, super::super::input::parse_backend(&backend)?)?;
        }
        "-o" => set_output(options, arguments.next())?,
        "--emit" => options.emit = parse_emit_kind(arguments.next())?,
        _ if options.input.is_none() && !argument.starts_with('-') => {
            options.input = Some(argument)
        }
        _ => return Err(super::super::input::argument_error("build", &argument)),
    }
    Ok(())
}

fn set_backend(options: &mut BuildOptions, backend: BackendKind) -> Result<(), String> {
    if options.backend.replace(backend).is_some() {
        return Err("duplicate backend option".to_owned());
    }
    Ok(())
}

fn set_output(options: &mut BuildOptions, output: Option<String>) -> Result<(), String> {
    if options.output.is_some() {
        return Err("duplicate output option".to_owned());
    }
    options.output = output;
    options.output.as_ref().map(|_| ()).ok_or_else(|| "missing output path after `-o`".to_owned())
}

fn parse_emit_kind(kind: Option<String>) -> Result<EmitKind, String> {
    let Some(kind) = kind else {
        return Err("missing value after `--emit`".to_owned());
    };
    match kind.as_str() {
        "obj" => Ok(EmitKind::Object),
        "exe" => Ok(EmitKind::Executable),
        _ => Err(format!("unsupported emission kind `{kind}`")),
    }
}
