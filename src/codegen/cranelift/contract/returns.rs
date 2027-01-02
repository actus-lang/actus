use std::collections::BTreeMap;

use cranelift_codegen::ir::InstBuilder;
use cranelift_frontend::FunctionBuilder;

use crate::codegen::BackendEmitError;
use crate::codegen::{BackendFunction, BackendInstruction, BackendValueId};

/// Returns from `function`. One with a return slot has written its result there.
/// REQ-CG-0122
pub(super) fn lower_return(
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    function: &BackendFunction,
    values: &BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
    aggregate_values: &BTreeMap<BackendValueId, Vec<cranelift_codegen::ir::Value>>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::Return { value, .. } = instruction else {
        return Err(BackendEmitError("Cranelift return instruction expected".to_owned()));
    };
    if let Some(value_id) = value
        && matches!(
            function.return_value.passing,
            crate::codegen::BackendReturnMode::DirectAggregate { .. }
        )
    {
        return lower_direct_aggregate_return(builder, *value_id, aggregate_values);
    }
    if function.hosted_entry_return && value.is_none() {
        let result = builder.ins().iconst(cranelift_codegen::ir::types::I32, 0);
        builder.ins().return_(&[result]);
        return Ok(());
    }
    let value = value
        .map(|value| {
            values.get(&value).copied().ok_or_else(|| {
                BackendEmitError(format!("Cranelift return value {} is unavailable", value.0))
            })
        })
        .transpose()?;
    match value {
        Some(value) => builder.ins().return_(&[value]),
        None => builder.ins().return_(&[]),
    };
    Ok(())
}

fn lower_direct_aggregate_return(
    builder: &mut FunctionBuilder<'_>,
    value: BackendValueId,
    aggregate_values: &BTreeMap<BackendValueId, Vec<cranelift_codegen::ir::Value>>,
) -> Result<(), BackendEmitError> {
    let fragments = aggregate_values.get(&value).ok_or_else(|| {
        BackendEmitError(format!("Cranelift aggregate return value {} is unavailable", value.0))
    })?;
    builder.ins().return_(fragments);
    Ok(())
}
