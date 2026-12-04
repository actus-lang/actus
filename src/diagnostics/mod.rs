mod catalog;
mod code;
mod fix;
mod model;
mod renderer;
mod strict_codes;

pub use catalog::{
    CatalogEntry, CatalogLookupError, catalog_entries, catalog_entry, find_catalog_entry,
};
pub use code::DiagnosticCode;
pub use fix::{DiagnosticFix, FixApplicability, FixEdit, FixError};
pub use model::{
    Diagnostic, DiagnosticCatalogError, DiagnosticDefinition, DiagnosticPhase,
    DiagnosticRelatedLocation, DiagnosticSeverity, sort_diagnostics, validate_diagnostic_catalog,
};
pub use renderer::{
    DiagnosticPlace, diagnostic_json, lex_diagnostic, module_diagnostic, parse_diagnostic,
    render_colored_diagnostic, render_diagnostic, render_json_diagnostics, render_lex_error,
    render_parse_error, render_semantic_error, render_unlocated_diagnostic,
    render_unlocated_semantic_error, semantic_diagnostic,
};
pub(crate) use renderer::{line_column, parse_error_fixes, semantic_error_fixes};
pub use strict_codes::{
    STRICT_ACTUS_FIXTURE_RUST_SOURCE, STRICT_BUNDLED_COMPONENT_MISSING, STRICT_CODE_RANGE_END,
    STRICT_CODE_RANGE_START, STRICT_CONFIGURATION_FAILURE, STRICT_DOCUMENTATION_CONTRADICTION,
    STRICT_DOCUMENTATION_MISREPRESENTATION, STRICT_DOCUMENTATION_MISSING,
    STRICT_DOCUMENTATION_RESTATEMENT, STRICT_DOCUMENTATION_SECTION,
    STRICT_LINKER_IDENTITY_MISMATCH, STRICT_LLVM_UNVERIFIED, STRICT_MANUAL_FREESTANDING_LINKER,
    STRICT_PACKAGE_IDENTITY_INVALID, STRICT_RUNTIME_METADATA_MISSING,
    STRICT_RUNTIME_TARGET_INCOMPATIBLE, STRICT_RUNTIME_UNSUPPORTED,
    STRICT_SOURCE_FILE_DECOMPOSITION, STRICT_SOURCE_FILE_HARD_LIMIT,
    STRICT_SOURCE_FILE_SPLIT_REQUIRED, STRICT_SOURCE_FUNCTION_DECOMPOSITION,
    STRICT_SOURCE_FUNCTION_HARD_LIMIT, STRICT_SOURCE_FUNCTION_SPLIT_REQUIRED,
    STRICT_SOURCE_LIMIT_SUPPRESSION, STRICT_WINDOWS_LIBRARIES_MISSING, StrictDiagnosticCategory,
    strict_code_category,
};

#[cfg(test)]
mod tests;
