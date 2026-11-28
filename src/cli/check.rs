use crate::SharedSourceMap;
use crate::cli::terminal_output::{errln, outln};
use crate::modules::{
    ModuleError, ModuleResolver, build_compilation_plan, parse_module, validate_compilation_plan,
};
use crate::session::CompilationSession;
use std::fs;

use super::conformance::{ConformanceMode, package_source_findings, parse_strict_option};
use super::diagnostics::frontend_findings;
use super::module_report::module_failure_finding;
use super::reporting::{Finding, FindingSink, TerminalSink};

pub(super) fn check_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_check_options(&mut arguments) {
        Ok(options) => options,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let explicit_input = options.input;
    let mut sink = TerminalSink;
    let configuration = match super::input::configuration_finding_for_input(
        explicit_input.as_deref(),
        options.mode,
    ) {
        Ok(configuration) => configuration,
        Err(finding) => {
            sink.report(finding);
            return 1;
        }
    };
    let input_path = super::input::entry_path(&configuration, explicit_input.as_deref());
    check_input(&configuration, &input_path, explicit_input.is_some(), options.mode, &mut sink)
}

struct CheckOptions {
    input: Option<String>,
    mode: ConformanceMode,
}

fn parse_check_options(arguments: impl Iterator<Item = String>) -> Result<CheckOptions, String> {
    let mut input = None;
    let mut mode = ConformanceMode::Standard;
    for argument in arguments {
        if parse_strict_option(&argument, &mut mode)? {
            continue;
        }
        if input.is_none() && !argument.starts_with('-') {
            input = Some(argument);
            continue;
        }
        return Err(super::input::argument_error("check", &argument));
    }
    Ok(CheckOptions { input, mode })
}

fn check_input(
    configuration: &crate::configuration::CompilerConfiguration,
    input_path: &std::path::Path,
    explicit: bool,
    mode: ConformanceMode,
    sink: &mut dyn FindingSink,
) -> i32 {
    if explicit
        && let Some(module_path) =
            super::input::module_path_for_file(configuration.source_root(), input_path)
    {
        return check_module(configuration, input_path, &module_path, mode, sink);
    }
    check_source(configuration, input_path, mode, sink)
}

fn check_source(
    configuration: &crate::configuration::CompilerConfiguration,
    input_path: &std::path::Path,
    mode: ConformanceMode,
    sink: &mut dyn FindingSink,
) -> i32 {
    let input = input_path.to_path_buf();
    let Some(source) = read_check_source(&input, sink) else { return 1 };
    let session = CompilationSession::new();
    let Some(program) = parse_check_source(&input, &session, &source, sink) else { return 1 };
    let Some(plan) = resolve_check_program(configuration, &input, &source, program, &session, sink)
    else {
        return 1;
    };
    analyze_check_program(&input, &source, session.source_map(), configuration, mode, plan, sink)
}

fn read_check_source(input: &std::path::Path, sink: &mut dyn FindingSink) -> Option<String> {
    match fs::read_to_string(input) {
        Ok(source) => Some(source),
        Err(error) => {
            sink.report(Finding::message(format!("cannot read `{}`: {error}", input.display())));
            None
        }
    }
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
            sink.report(module_failure_finding(session.source_map(), input, source, &error));
            None
        }
    }
}

fn analyze_check_program(
    input: &std::path::Path,
    source: &str,
    source_map: &SharedSourceMap,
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
        sink.report(module_failure_finding(source_map, input, source, &error));
        return 1;
    }
    finish_check(input, configuration, mode, sink)
}

/// The strict package checks and the success line, once the program is valid.
fn finish_check(
    input: &std::path::Path,
    configuration: &crate::configuration::CompilerConfiguration,
    mode: ConformanceMode,
    sink: &mut dyn FindingSink,
) -> i32 {
    let findings = package_source_findings(Some(input), configuration, mode);
    if !findings.is_empty() {
        sink.report_all(findings);
        return 1;
    }
    if mode.is_strict() {
        outln!("checked `{}` successfully (strict)", input.display());
    } else {
        outln!("checked `{}` successfully", input.display());
    }
    0
}

fn check_module(
    configuration: &crate::configuration::CompilerConfiguration,
    input_path: &std::path::Path,
    module_path: &str,
    mode: ConformanceMode,
    sink: &mut dyn FindingSink,
) -> i32 {
    let session = CompilationSession::new();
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
        Err(error) => return report_module_error(input_path, error, source_map, sink),
    };
    let plan = match build_compilation_plan(&program, &resolver) {
        Ok(plan) => plan,
        Err(error) => return report_module_error(input_path, error, source_map, sink),
    };
    if let Err(error) = validate_compilation_plan(
        &plan,
        configuration.target(),
        configuration.native_backend().backend().name(),
    ) {
        return report_module_error(input_path, error, source_map, sink);
    }
    finish_check(input_path, configuration, mode, sink)
}

fn report_module_error(
    input_path: &std::path::Path,
    error: ModuleError,
    source_map: &SharedSourceMap,
    sink: &mut dyn FindingSink,
) -> i32 {
    sink.report(module_failure_finding(source_map, input_path, "", &error));
    1
}
