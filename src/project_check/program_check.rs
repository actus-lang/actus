//! The checks of one entry file or module, once the configuration and the
//! session are known.

use std::path::{Path, PathBuf};

use crate::configuration::{CompilerConfiguration, PackageKind};
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticPhase};
use crate::lexer::SourceSpan;
use crate::modules::{
    AnalyzedPlan, ModuleError, ModuleResolver, analyze_compilation_plan, build_compilation_plan,
};
use crate::session::CompilationSession;
use crate::target::TargetSpec;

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
    match analyze_input(configuration, input_path, explicit, session, findings) {
        Some(analyzed) => {
            finish_check(session, (input_path, &analyzed), configuration, mode, findings)
        }
        None => 1,
    }
}

/// What one analysis of an input needs besides the configuration and the
/// session. A check fills it from the configuration; the language server
/// fills it with the target it was started for and, for a file of a module's
/// `tests` directory, the files that compile as part of the module
/// (ADR-0121).
pub(crate) struct AnalysisUnit<'a> {
    pub(crate) configuration: &'a CompilerConfiguration,
    pub(crate) input_path: &'a Path,
    /// The module the input is a file of, or `None` for an input that is
    /// analyzed as an entry file.
    pub(crate) module_path: Option<&'a str>,
    pub(crate) target: &'a TargetSpec,
    pub(crate) module_tests: Option<(String, Vec<PathBuf>)>,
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
    let module_path = explicit
        .then(|| {
            super::configuration_input::module_path_for_file(
                session,
                configuration.source_root(),
                input_path,
            )
        })
        .flatten();
    let unit = AnalysisUnit {
        configuration,
        input_path,
        module_path: module_path.as_deref(),
        target: configuration.target(),
        module_tests: None,
    };
    analyze_unit(&unit, session, findings)
}

/// Analyzes `unit` as `actus check` does: a module is analyzed as the unit a
/// project that imports it sees, any other input as an entry file. This is the
/// one analysis of a package, for the command line, the MCP server and the
/// language server (BUG-0181).
pub(crate) fn analyze_unit(
    unit: &AnalysisUnit<'_>,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    match unit.module_path {
        Some(module_path) => analyze_module(unit, module_path, session, findings),
        None => analyze_source(unit, session, findings),
    }
}

fn analyze_source(
    unit: &AnalysisUnit<'_>,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    let input = unit.input_path.to_path_buf();
    let source = read_check_source(session, &input, findings)?;
    let program = parse_check_source(&input, session, &source, findings)?;
    let program = if is_library_root(unit) { library_root_program(program) } else { program };
    let plan = resolve_check_program(unit, &source, program, session, findings)?;
    analyze_check_program(unit, &source, session, plan, findings)
}

/// Whether the input is the root file `lib.act` of a library package.
///
/// REQ-PKG-0060
fn is_library_root(unit: &AnalysisUnit<'_>) -> bool {
    let canonical = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    unit.configuration.package_kind() == PackageKind::Library
        && canonical(unit.input_path) == canonical(&unit.configuration.default_entry_path())
}

/// The program that stands for checking a library from its root file: each
/// `open <module>;` line of `lib.act` names a module of the package, and the
/// check loads it as the unit a project that imports it sees, so every module
/// the root reaches is analyzed (ADR-0140).
///
/// REQ-PKG-0060
fn library_root_program(mut program: crate::ast::Program) -> crate::ast::Program {
    for declaration in &mut program.declarations {
        let crate::ast::TopLevelDecl::OpenSibling(opened) = declaration else { continue };
        *declaration = crate::ast::TopLevelDecl::Import(crate::ast::ImportDecl {
            path: opened.name.clone(),
            alias: None,
            is_open: false,
            selected: Vec::new(),
            grouped: false,
            span: opened.span,
        });
    }
    program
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

/// The resolver of a check: the roots of the configuration, the package
/// identity and the session every read goes through.
fn check_resolver(unit: &AnalysisUnit<'_>, session: &CompilationSession) -> ModuleResolver {
    let configuration = unit.configuration;
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_canonical_packages(configuration.canonical_packages(), configuration.package_name())
    .with_package_identity(configuration.package_identity(), configuration.source_root())
    .with_session(session.clone());
    match &unit.module_tests {
        Some((module_path, files)) => resolver.with_module_tests(module_path, files.clone()),
        None => resolver,
    }
}

fn resolve_check_program(
    unit: &AnalysisUnit<'_>,
    source: &str,
    program: crate::ast::Program,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<crate::modules::ModuleCompilationPlan> {
    let resolver = check_resolver(unit, session);
    let plan = super::configuration_input::reject_production_tests(
        unit.configuration,
        unit.input_path,
        &program,
    )
    .and_then(|()| build_compilation_plan(&program, &resolver));
    match plan {
        Ok(plan) => Some(plan),
        Err(error) => {
            findings.push(module_failure_finding(
                session,
                unit.input_path,
                Some(source),
                &error,
                &[],
            ));
            None
        }
    }
}

fn analyze_check_program(
    unit: &AnalysisUnit<'_>,
    source: &str,
    session: &CompilationSession,
    plan: crate::modules::ModuleCompilationPlan,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    match analyze_compilation_plan(
        &plan,
        unit.target,
        unit.configuration.native_backend().backend().name(),
    ) {
        Ok(analyzed) => Some(analyzed),
        Err(error) => {
            let programs = plan_programs(&plan);
            findings.push(module_failure_finding(
                session,
                unit.input_path,
                Some(source),
                &error,
                &programs,
            ));
            None
        }
    }
}

/// The strict package checks, once the program is valid: the source limits and the
/// documentation of the package, and the conditionals in their short form that the analysis
/// of `analyzed` found (REQ-OWN-0117).
fn finish_check(
    session: &CompilationSession,
    (input, analyzed): (&Path, &AnalyzedPlan),
    configuration: &CompilerConfiguration,
    mode: ConformanceMode,
    findings: &mut Vec<Finding>,
) -> i32 {
    let mut package_findings = package_source_findings(session, Some(input), configuration, mode);
    package_findings.extend(super::implied_release_findings(
        session,
        analyzed,
        Some(input),
        configuration,
        mode,
    ));
    if !package_findings.is_empty() {
        findings.extend(package_findings);
        return 1;
    }
    0
}

fn analyze_module(
    unit: &AnalysisUnit<'_>,
    module_path: &str,
    session: &CompilationSession,
    findings: &mut Vec<Finding>,
) -> Option<AnalyzedPlan> {
    let resolver = check_resolver(unit, session);
    let program = module_import_program(module_path);
    let plan = match build_compilation_plan(&program, &resolver) {
        Ok(plan) => plan,
        Err(error) => {
            report_module_error(unit.input_path, error, session, &[], findings);
            return None;
        }
    };
    match analyze_compilation_plan(
        &plan,
        unit.target,
        unit.configuration.native_backend().backend().name(),
    ) {
        Ok(analyzed) => Some(analyzed),
        Err(error) => {
            let programs = plan_programs(&plan);
            report_module_error(unit.input_path, error, session, &programs, findings);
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
    session: &CompilationSession,
    programs: &[&crate::ast::Program],
    findings: &mut Vec<Finding>,
) {
    // The entry file is in the map once it has been read; without its text a
    // failure cannot be placed in it.
    let source = session.source_map().lock().source_of(input_path).map(str::to_owned);
    findings.push(module_failure_finding(session, input_path, source.as_deref(), &error, programs));
}

/// The programs of a compilation plan, which hold the declarations that a
/// semantic failure of the plan names.
fn plan_programs(plan: &crate::modules::ModuleCompilationPlan) -> Vec<&crate::ast::Program> {
    let mut programs = vec![plan.caller(), plan.local()];
    programs.extend(plan.units().iter().map(|unit| unit.implementation()));
    programs
}
