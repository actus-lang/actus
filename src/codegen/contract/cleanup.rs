use crate::ast::TypeName;

use super::super::model::LoweredCleanupInstruction;
use super::super::symbols::{SymbolIdentity, SymbolKind};
use super::{BackendContractError, BackendLayout, BackendValueId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackendCleanupBridge {
    BufferDrop,
    RegionDrop,
    AggregateDrop {
        size: u32,
        alignment: u32,
    },
    /// Frees the block of a box, whose contents ended before (REQ-STD-0018).
    BoxedDrop {
        size: u32,
        alignment: u32,
    },
    SecureZero {
        size: u32,
    },
    PerformanceDrop,
}

impl BackendCleanupBridge {
    /// Whether what ends is the runtime's storage behind a handle: a field or an element holds
    /// the handle, one word, and the runtime releases what the word names.
    /// REQ-CG-0087
    pub(in crate::codegen) fn releases_handle(self) -> bool {
        matches!(self, Self::BufferDrop | Self::RegionDrop)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackendCleanupArgument {
    Value,
    Address,
    FieldAddress,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackendCleanupResult {
    Ignored,
    Status,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackendCleanupBridgeDescriptor {
    pub bridge: BackendCleanupBridge,
    pub argument: BackendCleanupArgument,
    pub result: BackendCleanupResult,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackendCleanupField {
    pub offset: u32,
    pub size: u32,
    pub alignment: u32,
}

impl BackendCleanupField {
    /// Whether the field lies in a value of the layout `whole`. REQ-CLEAN-0100: a field without
    /// bytes is a place like any other, because its type may have a drop contract.
    fn validate_in(self, whole: BackendLayout) -> Result<(), BackendContractError> {
        let aligned = self.alignment.is_power_of_two()
            && self.offset.is_multiple_of(self.alignment)
            && self.size.is_multiple_of(self.alignment);
        let inside = self.offset <= whole.size && self.size <= whole.size - self.offset;
        if aligned && inside { Ok(()) } else { Err(BackendContractError::InvalidCleanupOperand) }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackendCleanupResolvedDescriptor {
    pub descriptor: BackendCleanupBridgeDescriptor,
    pub layout: BackendLayout,
    pub field: Option<BackendCleanupField>,
    pub performance_symbol: Option<SymbolIdentity>,
}

pub trait BackendCleanupProvider {
    fn resolve_binding(
        &self,
        type_name: Option<&TypeName>,
    ) -> Result<Option<BackendCleanupResolvedDescriptor>, BackendContractError>;

    fn resolve_field(
        &self,
        root_type: &TypeName,
        path: &str,
    ) -> Result<Option<BackendCleanupResolvedDescriptor>, BackendContractError>;

    fn resolve_partial_binding(
        &self,
        root_type: &TypeName,
        moved_fields: &[String],
    ) -> Result<Vec<BackendCleanupResolvedDescriptor>, BackendContractError> {
        moved_fields
            .iter()
            .filter_map(|path| match self.resolve_field(root_type, path) {
                Ok(Some(descriptor)) => Some(Ok(descriptor)),
                Ok(None) => None,
                Err(error) => Some(Err(error)),
            })
            .collect()
    }
}

impl BackendCleanupResolvedDescriptor {
    /// Materialize the validated bridge metadata as the operand consumed by a backend.
    pub fn operand(&self, value: BackendValueId) -> BackendCleanupOperand {
        BackendCleanupOperand {
            value,
            layout: self.layout,
            field: self.field,
            bridge: self.descriptor.bridge,
            argument: self.descriptor.argument,
            result: self.descriptor.result,
            performance_symbol: self.performance_symbol.clone(),
        }
    }

    pub fn validate(&self) -> Result<(), BackendContractError> {
        self.layout.validate()?;
        if matches!(self.descriptor.bridge, BackendCleanupBridge::PerformanceDrop)
            != self.performance_symbol.is_some()
        {
            return Err(BackendContractError::InvalidCleanupOperand);
        }
        if self
            .performance_symbol
            .as_ref()
            .is_some_and(|symbol| symbol.kind() != SymbolKind::Performance)
        {
            return Err(BackendContractError::InvalidCleanupOperand);
        }
        if matches!(self.descriptor.argument, BackendCleanupArgument::FieldAddress)
            != self.field.is_some()
        {
            return Err(BackendContractError::InvalidCleanupOperand);
        }
        self.field.map_or(Ok(()), |field| field.validate_in(self.layout))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackendCleanupOperand {
    pub value: BackendValueId,
    pub layout: BackendLayout,
    pub field: Option<BackendCleanupField>,
    pub bridge: BackendCleanupBridge,
    pub argument: BackendCleanupArgument,
    pub result: BackendCleanupResult,
    pub performance_symbol: Option<SymbolIdentity>,
}

pub(super) fn validate_cleanup_operand(
    action: &LoweredCleanupInstruction,
    operand: Option<BackendCleanupOperand>,
) -> Result<(), BackendContractError> {
    let requires_value = !matches!(action, LoweredCleanupInstruction::EndBorrow { .. });
    if requires_value != operand.is_some() {
        return Err(BackendContractError::InvalidCleanupOperand);
    }
    let Some(operand) = operand else { return Ok(()) };
    operand.layout.validate()?;
    if matches!(operand.bridge, BackendCleanupBridge::PerformanceDrop)
        != operand.performance_symbol.is_some()
    {
        return Err(BackendContractError::InvalidCleanupOperand);
    }
    if matches!(operand.bridge, BackendCleanupBridge::AggregateDrop { size: 0, .. })
        || matches!(operand.bridge, BackendCleanupBridge::SecureZero { size: 0 })
    {
        return Err(BackendContractError::InvalidCleanupOperand);
    }
    if matches!(operand.argument, BackendCleanupArgument::FieldAddress) != operand.field.is_some() {
        return Err(BackendContractError::InvalidCleanupOperand);
    }
    operand.field.map_or(Ok(()), |field| field.validate_in(operand.layout))
}

impl super::BackendReturn {
    /// The release of the heap block that an owned large aggregate `value` is
    /// returned from. The shared lowering gives such a value a block of its own
    /// (ADR-0046); the back end copies the value into the caller's return slot,
    /// then releases the block with this operand before it returns, because no
    /// owner of the verb releases a value it hands over. `None` for any other
    /// return, a view (`-> abs T`) among them.
    /// REQ-CLEAN-0084, BUG-0236
    pub fn returned_block_release(&self, value: BackendValueId) -> Option<BackendCleanupOperand> {
        let super::BackendValueType::Aggregate { layout } = self.ty else { return None };
        let owned = matches!(self.role, Some(crate::ast::Role::Erg));
        let slot = matches!(self.passing, super::BackendReturnMode::ReturnSlot { .. });
        if !owned || !slot || layout.size < crate::codegen::LARGE_AGGREGATE_THRESHOLD {
            return None;
        }
        Some(BackendCleanupOperand {
            value,
            layout,
            field: None,
            bridge: BackendCleanupBridge::AggregateDrop {
                size: layout.size,
                alignment: layout.alignment,
            },
            argument: BackendCleanupArgument::Value,
            result: BackendCleanupResult::Ignored,
            performance_symbol: None,
        })
    }
}

/// The action that names the release of a returned block: it belongs to no
/// binding of the verb.
pub fn returned_block_action() -> LoweredCleanupInstruction {
    LoweredCleanupInstruction::DropBinding {
        binding_index: usize::MAX,
        name: "returned storage".to_owned(),
    }
}
