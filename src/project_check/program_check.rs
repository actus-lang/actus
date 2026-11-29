//! The checks of one entry file or module, once the configuration and the
//! session are known.

use std::path::Path;

use crate::SharedSourceMap;
use crate::configuration::CompilerConfiguration;
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticPhase};
use crate::lexer::SourceSpan;
use crate::modules::{
    AnalyzedPlan, ModuleError, ModuleResolver, analyze_compilation_plan, build_compilation_plan,
};
use crate::session::CompilationSession;

use super::conformance_mode::ConformanceMode;
use super::finding::Finding;
use super::module_failure::module_failure_finding;
use super::package_sources::package_source_findings;
use super::source_findings::frontend_findings;

/// Checks the input and appends what it finds to `findings`. Returns the exit
/// status: `0` when the input and, in strict mode, the package are valid.
pub(super) fn check_input(
    configuration: &CompilerConfiguration,
    input_path: &Path,
    explicit: bool,
    mode: ConformanceMode,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> i32 {
    // The analysis is only validated here: its models are dropped at once.
    let valid = analyze_input(configuration, input_path, explicit, session, findings).is_some();
    if valid { finish_check(session, input_path, configuration, mode, findings) } else { 1 }
}

/// Loads and analyzes the input the way a check does, up to the strict package
/// checks. The analysis is `None` when the input is invalid; `findings` then
/// holds the failure.
pub(super) fn analyze_input(
    configuration: &CompilerConfiguration,
    input_path: &Path,
    explicit: bool,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    if explicit
        && let Some(module_path) = super::configuration_input::module_path_for_file(
            session,
            configuration.source_root(),
            input_path,
        )
    {
        return analyze_module(configuration, input_path, &module_path, session, findings);
    }
    analyze_source(configuration, input_path, session, findings)
}

fn analyze_source(
    configuration: &CompilerConfiguration,
    input_path: &Path,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    let input = input_path.to_path_buf();
    let source = read_check_source(session, &input, findings)?;
    let program = parse_check_source(&input, session, &source, findings)?;
    let plan = resolve_check_program(configuration, &input, &source, program, session, findings)?;
    analyze_check_program(&input, &source, session, configuration, plan, findings)
}

fn read_check_source(
    session: &CompilationSession,
    input: &Path,
    findings: &mut Vec<Finding>,
) -> Option<String> {
    match session.read_source(input) {
        Ok(source) => Some(source),
        Err(error) => {
            findings.push(read_failure_finding(input, &error));
            None
        }
    }
}

/// The finding of an input file that cannot be read: `E1105`, about the whole
/// file, like a module source file that cannot be read.
pub(super) fn read_failure_finding(input: &Path, error: &std::io::Error) -> Finding {
    let diagnostic = Diagnostic::error(
        DiagnosticCode::MODULE_READ_FAILURE.as_str(),
        SourceSpan::new(0, 0),
        format!("cannot read `{}`: {error}", input.display()),
    )
    .with_phase(DiagnosticPhase::Module);
    Finding::unlocated(Some(&input.display().to_string()), diagnostic)
}

fn parse_check_source(
    input: &Path,
    session: &CompilationSession,
    source: &str,
    findings: &mut Vec<Finding>,
) -> Option<crate::ast::Program> {
    match session.parse(input, source).program() {
        Ok(program) => Some(program),
        Err(error) => {
            findings.extend(frontend_findings(session.source_map(), input, source, &error));
            None
        }
    }
}

fn resolve_check_program(
    configuration: &CompilerConfiguration,
    input: &Path,
    source: &str,
    program: crate::ast::Program,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<crate::modules::ModuleCompilationPlan> {
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_package_identity(configuration.package_identity(), configuration.source_root())
    .with_session(session.clone());
    let plan = super::configuration_input::reject_production_tests(configuration, input, &program)
        .and_then(|()| build_compilation_plan(&program, &resolver));
    match plan {
        Ok(plan) => Some(plan),
        Err(error) => {
            findings.push(module_failure_finding(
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
    input: &Path,
    source: &str,
    session: &CompilationSession,
    configuration: &CompilerConfiguration,
    plan: crate::modules::ModuleCompilationPlan,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    match analyze_compilation_plan(
        &plan,
        configuration.target(),
        configuration.native_backend().backend().name(),
    ) {
        Ok(analyzed) => Some(analyzed),
        Err(error) => {
            let programs = plan_programs(&plan);
            findings.push(module_failure_finding(
                session.source_map(),
                input,
                Some(source),
                &error,
                &programs,
            ));
            None
        }
    }
}

/// The strict package checks, once the program is valid.
fn finish_check(
    session: &CompilationSession,
    input: &Path,
    configuration: &CompilerConfiguration,
    mode: ConformanceMode,
    findings: &mut Vec<Finding>,
) -> i32 {
    let package_findings = package_source_findings(Some(session), Some(input), configuration, mode);
    if !package_findings.is_empty() {
        findings.extend(package_findings);
        return 1;
    }
    0
}

fn analyze_module(
    configuration: &CompilerConfiguration,
    input_path: &Path,
    module_path: &str,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    let source_map = session.source_map();
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_package_identity(configuration.package_identity(), configuration.source_root())
    .with_session(session.clone());
    let program = module_import_program(module_path);
    let plan = match build_compilation_plan(&program, &resolver) {
        Ok(plan) => plan,
        Err(error) => {
            report_module_error(input_path, error, source_map, &[], findings);
            return None;
        }
    };
    match analyze_compilation_plan(
        &plan,
        configuration.target(),
        configuration.native_backend().backend().name(),
    ) {
        Ok(analyzed) => Some(analyzed),
        Err(error) => {
            let programs = plan_programs(&plan);
            report_module_error(input_path, error, source_map, &programs, findings);
            None
        }
    }
}

/// The program that stands for checking the module `module_path` on its own:
/// it imports the module and nothing else. The module is then loaded once, as
/// the unit it is when a project imports it, so a sibling that imports a child
/// module (which requires this module's parent facade) reaches the same unit
/// instead of a second copy of it (ADR-0108, ADR-0110).
fn module_import_program(module_path: &str) -> crate::ast::Program {
    let import = crate::ast::ImportDecl {
        path: module_path.to_owned(),
        alias: None,
        is_open: false,
        selected: Vec::new(),
        grouped: false,
        span: SourceSpan::new(0, 0),
    };
    crate::ast::Program {
        file_metadata: Vec::new(),
        declarations: vec![crate::ast::TopLevelDecl::Import(import)],
    }
}

fn report_module_error(
    input_path: &Path,
    error: ModuleError,
    source_map: &SharedSourceMap,
    programs: &[&crate::ast::Program],
    findings: &mut Vec<Finding>,
) {
    // The entry file is in the map once it has been read; without its text a
    // failure cannot be placed in it.
    let source = source_map.lock().source_of(input_path).map(str::to_owned);
    findings.push(module_failure_finding(
        source_map,
        input_path,
        source.as_deref(),
        &error,
        programs,
    ));
}

/// The programs of a compilation plan, which hold the declarations that a
/// semantic failure of the plan names.
fn plan_programs(plan: &crate::modules::ModuleCompilationPlan) -> Vec<&crate::ast::Program> {
    let mut programs = vec![plan.caller(), plan.local()];
    programs.extend(plan.units().iter().map(|unit| unit.implementation()));
    programs
}
