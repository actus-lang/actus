use cranelift_module::default_libcall_names;
use cranelift_object::{ObjectBuilder, ObjectModule};

use crate::configuration::NativeBackendConfiguration;
use crate::target::TargetSpec;

use super::build_isa_with_optimization;
use crate::codegen::BackendEmitError;

pub(crate) fn create_module(
    configuration: &NativeBackendConfiguration,
    target: &TargetSpec,
) -> Result<ObjectModule, BackendEmitError> {
    let isa = build_isa_with_optimization(
        target,
        configuration.position_independent(),
        configuration.optimization_level(),
    )
    .map_err(|error| BackendEmitError(error.to_string()))?;
    let builder = ObjectBuilder::new(isa, configuration.module_name(), default_libcall_names())
        .map_err(|error| BackendEmitError(error.to_string()))?;
    Ok(ObjectModule::new(builder))
}
