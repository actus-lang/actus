mod annotation;
mod collection;
mod compilation;
mod performances;
mod validation;

pub(super) use super::declarations::qualify_import_path;
pub(super) use compilation::build_module_compilation_plan_with_overlays;
pub use compilation::{
    ModuleCompilationPlan, build_compilation_plan, build_compilation_plan_with_overlays,
    build_test_compilation_plan,
};
pub(in crate::modules::aggregation) use performances::append_known_performances;
pub(crate) use validation::{
    AnalyzedPlan, AnalyzedProgram, analyze_compilation_plan, validate_compilation_plan,
    validate_plan_caller,
};
