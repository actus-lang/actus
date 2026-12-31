use super::super::super::{BackendValueId, BackendValueType};

#[derive(Clone)]
pub(crate) struct LoopValues {
    pub(crate) header: BackendValueId,
    pub(crate) body: BackendValueId,
    /// The index that the body reads, when it has another type than the number that is counted.
    pub(crate) index: Option<BackendValueId>,
    pub(crate) increment: BackendValueId,
    /// The index that a turn ends with as the number that is counted, when the types differ.
    pub(crate) counted: Option<BackendValueId>,
    pub(crate) one: BackendValueId,
    pub(crate) next: BackendValueId,
    pub(crate) condition: BackendValueId,
    pub(crate) header_carried: Vec<BackendValueId>,
    pub(crate) body_carried: Vec<BackendValueId>,
    pub(crate) increment_carried: Vec<BackendValueId>,
    pub(crate) exit_carried: Vec<BackendValueId>,
}

pub(crate) struct CarriedBinding {
    pub(crate) name: String,
    pub(crate) value: BackendValueId,
    pub(crate) ty: BackendValueType,
    pub(crate) nominal_type: Option<crate::ast::TypeName>,
    /// Whether the value before the loop owns a heap block. The binding then
    /// holds a block of its own on every edge, and each block parameter that
    /// carries it owns that block (REQ-CG-0026, BUG-0236).
    pub(crate) owns_heap_block: bool,
}
