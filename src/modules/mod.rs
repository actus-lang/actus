pub(crate) mod aggregation;
mod package_roots;
mod package_sources;
mod resolution_error;
mod resolver;

pub(crate) use aggregation::exported_annotated_declarations;
pub(crate) use aggregation::{
    AnalyzedPlan, AnalyzedProgram, analyze_compilation_plan, validate_compilation_plan,
    validate_plan_caller, validate_plan_scopes,
};
pub(crate) use aggregation::{DeclarationRegistry, ROOT_MODULE_PATH};
pub use aggregation::{
    DuplicateDeclaration, ExportedDeclaration, ExportedSymbol, ImportTargetCause,
    ImportTargetFailure, ModuleCompilationPlan, ModuleError, ModuleExports, ModuleIdentity,
    ModuleLocation, ModuleNamespace, ModuleObjectOwner, ModuleObjectPlan, ModuleObjectUnit,
    ModuleSource, ModuleSourceKind, ModuleUnit, OutOfScopeReference, PrivateCause, ScopeViolation,
    analyze_module, analyze_module_program, analyze_module_unit, analyze_module_with_overlays,
    analyze_module_with_overlays_for_target, analyze_program_with_imports, analyze_with_imports,
    analyze_with_imports_for_target, analyze_with_imports_with_overlays_for_target,
    build_compilation_plan, build_compilation_plan_with_overlays, build_test_compilation_plan,
    check_unique_declarations, exported_declarations, exports_module, exports_module_with_overlays,
    load_module_unit, load_module_unit_with_overlays, parse_module, reject_test_verbs,
    resolve_imports,
};
pub use package_sources::{PackageRole, PackageSourceIdentity};
pub use resolver::{ModuleResolutionError, ModuleResolver, ResolvedChildModule, ResolvedModule};
