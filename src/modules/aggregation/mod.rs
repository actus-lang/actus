mod analysis;
mod collision;
mod declarations;
mod exports;
mod identity;
mod import_target;
mod objects;
mod parsing;
mod plan;
pub(crate) mod registry;
mod scope;
mod types;
mod unit;
mod validation;
mod visibility;

pub use analysis::{
    analyze_module, analyze_module_program, analyze_module_unit, analyze_module_with_overlays,
    analyze_module_with_overlays_for_target, analyze_program_with_imports, analyze_with_imports,
    analyze_with_imports_for_target, analyze_with_imports_with_overlays_for_target,
    resolve_imports,
};
pub(crate) use exports::exported_annotated_declarations;
pub use exports::{
    ExportedDeclaration, exported_declarations, exports_module, exports_module_with_overlays,
};
pub use identity::ModuleNamespace;
pub use import_target::{ImportTargetCause, ImportTargetFailure};
pub use objects::{ModuleObjectOwner, ModuleObjectPlan, ModuleObjectUnit};
pub use parsing::parse_module;
pub(crate) use plan::{
    AnalyzedPlan, AnalyzedProgram, analyze_compilation_plan, validate_compilation_plan,
    validate_plan_caller,
};
pub use plan::{
    ModuleCompilationPlan, build_compilation_plan, build_compilation_plan_with_overlays,
    build_test_compilation_plan,
};
pub(crate) use registry::{DeclarationRegistry, ROOT_MODULE_PATH};
pub(crate) use scope::validate_plan_scopes;
pub use types::{
    DuplicateDeclaration, ExportedSymbol, ModuleError, ModuleExports, ModuleLocation,
    OutOfScopeReference, PrivateCause, ScopeViolation,
};
pub use unit::{
    ModuleIdentity, ModuleSource, ModuleSourceKind, ModuleUnit, load_module_unit,
    load_module_unit_with_overlays,
};
pub use validation::{check_unique_declarations, reject_test_verbs};
