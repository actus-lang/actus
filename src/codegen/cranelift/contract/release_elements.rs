//! REQ-CLEAN-0033: the release of the elements of an array, a loop from the
//! last element to the first, so the code does not grow with the array.

use cranelift_codegen::ir::{BlockArg, InstBuilder, Value};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;
use cranelift_object::ObjectModule;

use super::dispatch::{LoweringState, lower_instruction};
use crate::codegen::{BackendEmitError, BackendInstruction, BackendValueId};

pub(super) fn lower(
    module: &mut ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    state: &mut LoweringState<'_>,
) -> Result<(), BackendEmitError> {
    let BackendInstruction::ReleaseElements {
        condition,
        base,
        offset,
        count,
        element_layout,
        element,
        release,
        ..
    } = instruction
    else {
        return Err(BackendEmitError("Cranelift release of elements expected".to_owned()));
    };
    let number = module.isa().pointer_type();
    let condition = condition.map(|condition| value_of(state, condition)).transpose()?;
    let base = value_of(state, *base)?;
    let (each, next) = (builder.create_block(), builder.create_block());
    let left = builder.append_block_param(each, number);
    let count = builder.ins().iconst(number, i64::from(*count));
    match condition {
        Some(condition) => {
            builder.ins().brif(condition, each, &[BlockArg::Value(count)], next, &[]);
        }
        None => {
            builder.ins().jump(each, &[BlockArg::Value(count)]);
        }
    }
    builder.switch_to_block(each);
    let index = builder.ins().iadd_imm_s(left, -1);
    let size = builder.ins().iconst(number, i64::from(element_layout.size));
    let distance = builder.ins().imul(index, size);
    let distance = builder.ins().iadd_imm_s(distance, i64::from(*offset));
    let address = builder.ins().iadd(base, distance);
    state.values.insert(*element, address);
    for step in release {
        lower_instruction(module, builder, step, state)?;
    }
    builder.ins().brif(index, each, &[BlockArg::Value(index)], next, &[]);
    builder.seal_block(each);
    builder.seal_block(next);
    builder.switch_to_block(next);
    Ok(())
}

fn value_of(state: &LoweringState<'_>, id: BackendValueId) -> Result<Value, BackendEmitError> {
    let missing = || BackendEmitError(format!("Cranelift release value {} is unavailable", id.0));
    state.values.get(&id).copied().ok_or_else(missing)
}
