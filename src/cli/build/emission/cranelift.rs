use super::EmittedObject;
use crate::codegen::{BackendEmitError, BackendSymbolBindings};
use crate::configuration::CompilerConfiguration;

/// Emits the program as one Cranelift object (ADR-0113).
pub(super) fn emit_program_object(
    units: &super::shared::BuiltUnits,
    symbol: &str,
    configuration: &CompilerConfiguration,
    bindings: &BackendSymbolBindings,
    check_locations: Option<&crate::session::SharedSourceMap>,
) -> Result<EmittedObject, BackendEmitError> {
    let program = super::shared::lower_program(
        units,
        symbol,
        configuration,
        bindings,
        "Cranelift shared",
        check_locations,
    )?;
    let bytes = crate::codegen::cranelift::emit_contract_module_object_with_local_symbols(
        &program.module,
        &program.local_symbols,
        configuration.native_backend(),
        configuration.target(),
    )?;
    Ok(EmittedObject {
        name: "root".to_owned(),
        bytes,
        symbols: program
            .module
            .functions
            .iter()
            .map(|function| function.symbol.as_str().to_owned())
            .collect(),
    })
}
