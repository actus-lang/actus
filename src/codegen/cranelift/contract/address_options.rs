//! The values of an `Option` whose payload is an address: the address itself, or the null address
//! for `None`, as [`BackendValueType::NichePointerOption`] holds them.

use std::collections::BTreeMap;

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{InstBuilder, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;
use cranelift_object::ObjectModule;

use crate::codegen::abi::{OPTION_NONE, OPTION_SOME};
use crate::codegen::{BackendEmitError, BackendInstruction, BackendValueId};

pub(super) fn lower(
    module: &ObjectModule,
    builder: &mut FunctionBuilder<'_>,
    instruction: &BackendInstruction,
    values: &mut BTreeMap<BackendValueId, cranelift_codegen::ir::Value>,
) -> Result<(), BackendEmitError> {
    let held = |value: &BackendValueId| {
        values.get(value).copied().ok_or_else(|| {
            BackendEmitError(format!("Cranelift address option {} is unavailable", value.0))
        })
    };
    let (result, value) = match instruction {
        BackendInstruction::AddressOptionConstruct { result, payload: Some(payload), .. } => {
            (*result, held(payload)?)
        }
        BackendInstruction::AddressOptionConstruct { result, payload: None, .. } => {
            (*result, builder.ins().iconst(module.isa().pointer_type(), 0))
        }
        BackendInstruction::AddressOptionPayload { result, subject, .. } => {
            (*result, held(subject)?)
        }
        BackendInstruction::AddressOptionTag { result, subject, .. } => {
            let is_none = builder.ins().icmp_imm_s(IntCC::Equal, held(subject)?, 0);
            let some = builder.ins().iconst(types::I32, i64::from(OPTION_SOME));
            let none = builder.ins().iconst(types::I32, i64::from(OPTION_NONE));
            (*result, builder.ins().select(is_none, none, some))
        }
        _ => {
            let message = "Cranelift address option instruction expected";
            return Err(BackendEmitError(message.to_owned()));
        }
    };
    values.insert(result, value);
    Ok(())
}
