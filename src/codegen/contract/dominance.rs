use std::collections::BTreeMap;

use super::super::{BackendBlock, BackendBlockId, BackendParameter};
use super::dominators::DominatorTree;
use super::{BackendContractError, BackendInstruction, BackendValueId};

#[derive(Clone, Copy, Debug)]
struct ValueDefinition {
    block: BackendBlockId,
    instruction: usize,
}

pub(super) fn validate_cleanup_value_dominance(
    entry: BackendBlockId,
    parameters: &[BackendParameter],
    blocks: &[BackendBlock],
) -> Result<(), BackendContractError> {
    let definitions = collect_value_definitions(entry, parameters, blocks);
    let dominators = DominatorTree::of(entry, blocks);
    for block in blocks {
        for (instruction, operation) in block.instructions.iter().enumerate() {
            let released = match operation {
                BackendInstruction::EachElement { base, .. } => Some(*base),
                _ => operation.cleanup_operand().map(|operand| operand.value),
            };
            let Some(released) = released else {
                continue;
            };
            let Some(definition) = definitions.get(&released) else {
                return Err(BackendContractError::InvalidCleanupOperand);
            };
            let valid = definition.block == block.id
                && (definition.instruction == usize::MAX || definition.instruction < instruction)
                || definition.block != block.id && dominators.dominates(definition.block, block.id);
            if !valid {
                return Err(BackendContractError::InvalidCleanupOperand);
            }
        }
    }
    Ok(())
}

fn collect_value_definitions(
    entry: BackendBlockId,
    parameters: &[BackendParameter],
    blocks: &[BackendBlock],
) -> BTreeMap<BackendValueId, ValueDefinition> {
    let mut definitions: BTreeMap<BackendValueId, ValueDefinition> = parameters
        .iter()
        .enumerate()
        .map(|(index, _)| {
            (
                BackendValueId(index as u32),
                ValueDefinition { block: entry, instruction: usize::MAX },
            )
        })
        .collect();
    for block in blocks {
        for parameter in &block.parameters {
            definitions.insert(
                parameter.value,
                ValueDefinition { block: block.id, instruction: usize::MAX },
            );
        }
        for (instruction, operation) in block.instructions.iter().enumerate() {
            if let Some(value) = operation.result() {
                definitions.insert(value, ValueDefinition { block: block.id, instruction });
            }
        }
    }
    definitions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::{BackendCleanupAction, BackendCleanupArgument, BackendCleanupBridge};
    use crate::lexer::SourceSpan;

    #[test]
    fn rejects_cleanup_value_defined_only_on_sibling_branch() {
        let span = SourceSpan { start: 0, end: 1 };
        let operand = super::super::BackendCleanupOperand {
            value: BackendValueId(1),
            layout: super::super::BackendLayout { size: 8, alignment: 8 },
            field: None,
            bridge: BackendCleanupBridge::BufferDrop,
            argument: BackendCleanupArgument::Value,
            result: super::super::BackendCleanupResult::Ignored,
            performance_symbol: None,
        };
        let blocks = vec![
            BackendBlock {
                id: BackendBlockId(0),
                parameters: Vec::new(),
                instructions: vec![BackendInstruction::Branch {
                    condition: BackendValueId(0),
                    then_block: BackendBlockId(1),
                    else_block: BackendBlockId(2),
                    then_arguments: Vec::new(),
                    else_arguments: Vec::new(),
                    span,
                }],
            },
            BackendBlock {
                id: BackendBlockId(1),
                parameters: Vec::new(),
                instructions: vec![BackendInstruction::Constant {
                    result: BackendValueId(1),
                    ty: super::super::BackendValueType::Bool,
                    value: 1,
                    span,
                }],
            },
            BackendBlock {
                id: BackendBlockId(2),
                parameters: Vec::new(),
                instructions: vec![BackendInstruction::Cleanup {
                    action: BackendCleanupAction::DropBinding {
                        binding_index: 0,
                        name: "buffer".to_owned(),
                    },
                    operand: Some(operand),
                    span,
                }],
            },
        ];
        assert_eq!(
            validate_cleanup_value_dominance(BackendBlockId(0), &[], &blocks),
            Err(BackendContractError::InvalidCleanupOperand)
        );
    }
}
