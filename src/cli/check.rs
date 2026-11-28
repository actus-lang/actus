use crate::SharedSourceMap;
use crate::cli::terminal_output::{errln, outln};
use crate::configuration::MissingLockfile;
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticPhase};
use crate::lexer::SourceSpan;
use crate::modules::{
    ModuleError, ModuleResolver, build_compilation_plan, parse_module, validate_compilation_plan,
};
use crate::session::{CompilationSession, SourceOverlays};
use std::io::Read;

use super::conformance::{ConformanceMode, package_source_findings, parse_strict_option};
use super::diagnostics::frontend_findings;
use super::module_report::module_failure_finding;
use super::output_format::{OutputFormat, parse_format_option};
use super::reporting::{Finding, FindingSink, JsonSink, TerminalSink};

pub(super) fn check_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_check_options(&mut arguments) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    match options.format {
        OutputFormat::Human => run_check(&options, &mut TerminalSink).0,
        OutputFormat::Json => check_json(&options),
    }
}

/// Runs the check and writes its one JSON document: nothing else is written
/// on either stream (ADR-0127).
fn check_json(options: &CheckOptions) -> i32 {
    let mut sink = JsonSink::default();
    let (status, input) = run_check(options, &mut sink);
    let document = sink.check_document(&input, options.mode.is_strict(), status == 0);
    match serde_json::to_string_pretty(&document) {
        Ok(text) => outln!("{text}"),
        Err(error) => {
            errln!("error: cannot serialize the check document: {error}");
            return 1;
        }
    }
    status
}

/// Checks the input and reports into `sink`. Returns the exit status and the
/// input as the success line names it; a failure before the entry file is
/// known names the input argument, or the project directory. The path of
/// `--stdin-path` is the input when no positional input is given.
fn run_check(options: &CheckOptions, sink: &mut dyn FindingSink) -> (i32, String) {
    let explicit_input = options.input.as_deref().or(options.stdin_path.as_deref());
    let configuration = match super::input::configuration_finding_for_input(
        explicit_input,
        options.mode,
        MissingLockfile::Require,
    ) {
        Ok(configuration) => configuration,
        Err(finding) => {
            sink.report(finding);
            return (1, explicit_input.map_or_else(project_directory, str::to_owned));
        }
    };
    let input_path = super::input::entry_path(&configuration, explicit_input);
    let session = match session_with_stdin(options.stdin_path.as_deref()) {
        Ok(session) => session,
        Err((path, error)) => {
            sink.report(read_failure_finding(&path, &error));
            return (1, input_path.display().to_string());
        }
    };
    let status = check_input(
        &configuration,
        &input_path,
        explicit_input.is_some(),
        options.mode,
        &session,
        sink,
    );
    (status, input_path.display().to_string())
}

/// The compilation session of one check: standard input, when `--stdin-path`
/// names a file, is that file's text. Nothing is written to disk (ADR-0127).
/// Standard input that is not UTF-8 is a read failure of that file.
fn session_with_stdin(
    stdin_path: Option<&str>,
) -> Result<CompilationSession, (std::path::PathBuf, std::io::Error)> {
    let Some(stdin_path) = stdin_path else { return Ok(CompilationSession::new()) };
    let path = std::path::PathBuf::from(stdin_path);
    let mut bytes = Vec::new();
    std::io::stdin().lock().read_to_end(&mut bytes).map_err(|error| (path.clone(), error))?;
    let text = String::from_utf8(bytes).map_err(|_| {
        (
            path.clone(),
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "stream did not contain valid UTF-8",
            ),
        )
    })?;
    let mut overlays = SourceOverlays::new();
    overlays.insert(&path, text);
    Ok(CompilationSession::with_overlays(overlays))
}

fn project_directory() -> String {
    std::env::current_dir().map_or_else(|_| ".".to_owned(), |path| path.display().to_string())
}

struct CheckOptions {
    input: Option<String>,
    stdin_path: Option<String>,
    mode: ConformanceMode,
    format: OutputFormat,
}

fn parse_check_options(
    mut arguments: impl Iterator<Item = String>,
) -> Result<CheckOptions, String> {
    let mut input = None;
    let mut stdin_path = None;
    let mut mode = ConformanceMode::Standard;
    let mut format = None;
    while let Some(argument) = arguments.next() {
        if parse_strict_option(&argument, &mut mode)?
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
    Ok(CheckOptions { input, stdin_path, mode, format: format.unwrap_or_default() })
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

fn check_input(
    configuration: &crate::configuration::CompilerConfiguration,
    input_path: &std::path::Path,
    explicit: bool,
    mode: ConformanceMode,
    session: &CompilationSession,
    sink: &mut dyn FindingSink,
) -> i32 {
    if explicit
        && let Some(module_path) =
            super::input::module_path_for_file(session, configuration.source_root(), input_path)
    {
        return check_module(configuration, input_path, &module_path, mode, session, sink);
    }
    check_source(configuration, input_path, mode, session, sink)
}

fn check_source(
    configuration: &crate::configuration::CompilerConfiguration,
    input_path: &std::path::Path,
    mode: ConformanceMode,
    session: &CompilationSession,
    sink: &mut dyn FindingSink,
) -> i32 {
    let input = input_path.to_path_buf();
    let Some(source) = read_check_source(session, &input, sink) else { return 1 };
    let Some(program) = parse_check_source(&input, session, &source, sink) else { return 1 };
    let Some(plan) = resolve_check_program(configuration, &input, &source, program, session, sink)
    else {
        return 1;
    };
    analyze_check_program(&input, &source, session, configuration, mode, plan, sink)
}

fn read_check_source(
    session: &CompilationSession,
    input: &std::path::Path,
    sink: &mut dyn FindingSink,
) -> Option<String> {
    match session.read_source(input) {
        Ok(source) => Some(source),
        Err(error) => {
            sink.report(read_failure_finding(input, &error));
            None
        }
    }
}

/// The finding of an input file that cannot be read: `E1105`, about the whole
/// file, like a module source file that cannot be read.
fn read_failure_finding(input: &std::path::Path, error: &std::io::Error) -> Finding {
    let diagnostic = Diagnostic::error(
        DiagnosticCode::MODULE_READ_FAILURE.as_str(),
        SourceSpan::new(0, 0),
        format!("cannot read `{}`: {error}", input.display()),
    )
    .with_phase(DiagnosticPhase::Module);
    Finding::unlocated(Some(&input.display().to_string()), diagnostic)
}

fn parse_check_source(
    input: &std::path::Path,
    session: &CompilationSession,
    source: &str,
    sink: &mut dyn FindingSink,
) -> Option<crate::ast::Program> {
    match session.parse(input, source).program() {
        Ok(program) => Some(program),
        Err(error) => {
            sink.report_all(frontend_findings(session.source_map(), input, source, &error));
            None
        }
    }
}

fn resolve_check_program(
    configuration: &crate::configuration::CompilerConfiguration,
    input: &std::path::Path,
    source: &str,
    program: crate::ast::Program,
    session: &CompilationSession,
    sink: &mut dyn FindingSink,
) -> Option<crate::modules::ModuleCompilationPlan> {
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_package_identity(configuration.package_identity(), configuration.source_root())
    .with_session(session.clone());
    let plan = super::input::reject_production_tests(configuration, input, &program)
        .and_then(|()| build_compilation_plan(&program, &resolver));
    match plan {
        Ok(plan) => Some(plan),
        Err(error) => {
            sink.report(module_failure_finding(
                session.source_map(),
                input,
                Some(source),
                &error,
                &[],
            ));
            None
        }
    }
}

fn analyze_check_program(
    input: &std::path::Path,
    source: &str,
    session: &CompilationSession,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
    plan: crate::modules::ModuleCompilationPlan,
    sink: &mut dyn FindingSink,
) -> i32 {
    if let Err(error) = validate_compilation_plan(
        &plan,
        configuration.target(),
        configuration.native_backend().backend().name(),
    ) {
        let programs = plan_programs(&plan);
        sink.report(module_failure_finding(
            session.source_map(),
            input,
            Some(source),
            &error,
            &programs,
        ));
        return 1;
    }
    finish_check(session, input, configuration, mode, sink)
}

/// The strict package checks and the success line, once the program is valid.
fn finish_check(
    session: &CompilationSession,
    input: &std::path::Path,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
    sink: &mut dyn FindingSink,
) -> i32 {
    let findings = package_source_findings(Some(session), Some(input), configuration, mode);
    if !findings.is_empty() {
        sink.report_all(findings);
        return 1;
    }
    let strict = if mode.is_strict() { " (strict)" } else { "" };
    sink.report_success(format!("checked `{}` successfully{strict}", input.display()));
    0
}

fn check_module(
    configuration: &crate::configuration::CompilerConfiguration,
    input_path: &std::path::Path,
    module_path: &str,
    mode: ConformanceMode,
    session: &CompilationSession,
    sink: &mut dyn FindingSink,
) -> i32 {
    let source_map = session.source_map();
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_package_identity(configuration.package_identity(), configuration.source_root())
    .with_session(session.clone());
    let program = match parse_module(&resolver, module_path) {
        Ok(program) => program,
        Err(error) => return report_module_error(input_path, error, source_map, &[], sink),
    };
    let plan = match build_compilation_plan(&program, &resolver) {
        Ok(plan) => plan,
        Err(error) => return report_module_error(input_path, error, source_map, &[], sink),
    };
    if let Err(error) = validate_compilation_plan(
        &plan,
        configuration.target(),
        configuration.native_backend().backend().name(),
    ) {
        let programs = plan_programs(&plan);
        return report_module_error(input_path, error, source_map, &programs, sink);
    }
    finish_check(session, input_path, configuration, mode, sink)
}

fn report_module_error(
    input_path: &std::path::Path,
    error: ModuleError,
    source_map: &SharedSourceMap,
    programs: &[&crate::ast::Program],
    sink: &mut dyn FindingSink,
) -> i32 {
    // The entry file is in the map once it has been read; without its text a
    // failure cannot be placed in it.
    let source = source_map.lock().source_of(input_path).map(str::to_owned);
    sink.report(module_failure_finding(
        source_map,
        input_path,
        source.as_deref(),
        &error,
        programs,
    ));
    1
}

/// The programs of a compilation plan, which hold the declarations that a
/// semantic failure of the plan names.
fn plan_programs(plan: &crate::modules::ModuleCompilationPlan) -> Vec<&crate::ast::Program> {
    let mut programs = vec![plan.caller(), plan.local()];
    programs.extend(plan.units().iter().map(|unit| unit.implementation()));
    programs
}
