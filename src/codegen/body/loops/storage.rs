// Loop-owned storage of the carried aggregates and enums.
//
// An aggregate or an enum is passed between blocks as the address of its
// bytes, and the storage that an instruction writes is the same on every
// iteration. A carried value that the body built in iteration `k` would still
// point into that storage when the same instruction ran again in iteration
// `k + 1`, so the new value overwrote the old one before the assignment
// released it (bug #234). The header therefore copies every such value into
// storage that only the header writes, before the body or the exit sees it.

use super::super::super::{
    BackendInstruction, BackendLayout, BackendValueId, BackendValueType, LARGE_AGGREGATE_THRESHOLD,
};
use super::super::BodyLowering;
use super::CarriedBinding;
use crate::lexer::SourceSpan;

/// The values a loop header passes on, and the copies that produce them.
pub(super) struct HeaderStorage {
    pub(super) instructions: Vec<BackendInstruction>,
    pub(super) values: Vec<BackendValueId>,
}

/// The layout of the bytes that a carried value of type `ty` points to, when
/// the value is the address of stack storage that an instruction reuses on
/// every iteration. An enum is such storage whatever its size (bug #237). A
/// large aggregate that an owner holds has a heap block of its own
/// (REQ-CG-0026) and a niche `Option` is the pointer itself, so neither is
/// copied.
/// REQ-CG-0023, BUG-0237
fn reused_storage_layout(ty: BackendValueType) -> Option<BackendLayout> {
    match ty {
        BackendValueType::Aggregate { layout } => {
            (layout.size < LARGE_AGGREGATE_THRESHOLD).then_some(layout)
        }
        BackendValueType::Enum { layout } if !layout.niche_pointer => Some(layout.layout),
        _ => None,
    }
}

impl<P: super::super::BackendExpressionProvider> BodyLowering<'_, P> {
    /// Copies each carried aggregate or enum that arrives at a loop header as
    /// `arrived` into storage that only the header writes, and returns the
    /// copies with the values to pass on. The copies are made in two stages
    /// when more than one value is copied, because one value may arrive at
    /// the address another one is copied to (`y = x; x = ...;`). An `ins`
    /// loan of an aggregate is not copied: its storage belongs to the caller.
    /// REQ-CG-0023, BUG-0234
    pub(super) fn copy_carried_storage(
        &mut self,
        carried: &[CarriedBinding],
        arrived: &[BackendValueId],
        span: SourceSpan,
    ) -> HeaderStorage {
        let mut copies = carried
            .iter()
            .zip(arrived)
            .enumerate()
            .filter(|(_, (binding, _))| !self.provider.is_aggregate_loan(&binding.name))
            .filter_map(|(index, (binding, value))| {
                reused_storage_layout(binding.ty).map(|layout| (index, *value, layout))
            })
            .collect::<Vec<_>>();
        let mut storage = HeaderStorage { instructions: Vec::new(), values: arrived.to_vec() };
        let stages = if copies.len() > 1 { 2 } else { 1 };
        for _ in 0..stages {
            for (index, value, layout) in &mut copies {
                *value = self.copy_storage(
                    &carried[*index],
                    *value,
                    *layout,
                    span,
                    &mut storage.instructions,
                );
            }
        }
        for (index, value, _) in copies {
            storage.values[index] = value;
        }
        storage
    }

    /// Copies the bytes of `binding`'s value at `source` into new storage
    /// and returns the copy.
    fn copy_storage(
        &mut self,
        binding: &CarriedBinding,
        source: BackendValueId,
        layout: BackendLayout,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        let result = self.provider.allocate_value(binding.ty);
        if let Some(type_name) = &binding.nominal_type {
            self.provider.remember_nominal_type(result, type_name.clone());
        }
        let frame = matches!(binding.ty, BackendValueType::Enum { .. });
        instructions.push(BackendInstruction::AggregateCopy {
            result,
            source,
            layout,
            frame,
            span,
        });
        result
    }
}
