use crate::cli::terminal_output::errln;
use std::fs;
use std::path::Path;

use crate::configuration::CompilerConfiguration;
use crate::modules::{
    ModuleCompilationPlan, ModuleResolver, analyze_compilation_plan, build_compilation_plan,
};
use crate::session::CompilationSession;

use super::super::diagnostics::report_frontend_error;
use super::super::module_report::report_module_failure;
use super::super::reporting::ExplainHint;

pub(super) fn load_build_program(
    hint: &ExplainHint,
    input: &str,
    configuration: &CompilerConfiguration,
) -> Option<(String, ModuleCompilationPlan, CompilationSession)> {
    let session = CompilationSession::new();
    let source = read_build_source(input)?;
    let program = parse_build_source(hint, input, &session, &source)?;
    let program = resolve_build_program(hint, input, &source, program, configuration, &session)?;
    Some((source, program, session))
}

fn read_build_source(input: &str) -> Option<String> {
    match fs::read_to_string(input) {
        Ok(source) => Some(source),
        Err(error) => {
            errln!("error: cannot read `{input}`: {error}");
            None
        }
    }
}

fn parse_build_source(
    hint: &ExplainHint,
    input: &str,
    session: &CompilationSession,
    source: &str,
) -> Option<crate::ast::Program> {
    match session.parse(input, source).program() {
        Ok(program) => Some(program),
        Err(error) => {
            report_frontend_error(hint, session.source_map(), Path::new(input), source, &error);
            None
        }
    }
}

fn resolve_build_program(
    hint: &ExplainHint,
    input: &str,
    source: &str,
    program: crate::ast::Program,
    configuration: &CompilerConfiguration,
    session: &CompilationSession,
) -> Option<ModuleCompilationPlan> {
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_canonical_packages(configuration.canonical_packages(), configuration.package_name())
    .with_package_identity(configuration.package_identity(), configuration.source_root())
    .with_session(session.clone());
    let plan =
        crate::cli::input::reject_production_tests(configuration, Path::new(input), &program)
            .and_then(|()| build_compilation_plan(&program, &resolver));
    match plan {
        Ok(plan) => Some(plan),
        Err(error) => {
            report_module_failure(hint, session, Path::new(input), source, &error);
            None
        }
    }
}

/// Validates `plan` and returns what the analysis recorded about its programs, or reports the
/// failure and returns `None`.
pub(super) fn validate_plan(
    hint: &ExplainHint,
    input: &str,
    source: &str,
    plan: &ModuleCompilationPlan,
    configuration: &CompilerConfiguration,
    session: &CompilationSession,
) -> Option<crate::modules::AnalyzedPlan> {
    let backend = configuration.native_backend().backend().name();
    match analyze_compilation_plan(plan, configuration.target(), backend) {
        Ok(analyzed) => Some(analyzed),
        Err(error) => {
            report_module_failure(hint, session, Path::new(input), source, &error);
            None
        }
    }
}
