//! The heap block of an owner that a later statement gives a new value
//! (REQ-CG-0026, BUG-0272). The value an assignment stores is in a heap block
//! of its own, so the first value has to be in one too: where paths join, one
//! name then holds a block on every path, and the block of the value that is
//! replaced is released by the assignment that replaces it. The analyzer rejects
//! shadowing, so an assignment to the name in the rest of the block is one to
//! this owner.

use super::loops::carried::collect_assignment_names;
use super::{BackendExpressionProvider, BackendInstruction, BodyLowering};
use crate::ast::{CaseBody, CaseBranch, CaseMode, Pattern, Role, Stmt, VariantPayload};
use crate::lexer::SourceSpan;

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    /// Puts the value of the owner that `declaration` declares into a heap
    /// block of its own, for an owner that a later statement assigns to.
    /// REQ-CG-0026, BUG-0272
    pub(super) fn own_reassigned_owner(
        &mut self,
        declaration: &Stmt,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        if let Stmt::OwnerDecl { role: Role::Erg, name, span, .. } = declaration {
            self.own_value(name, *span, instructions);
        }
    }

    /// Puts each value that the pattern of `branch` takes out of a `case dat`
    /// subject into a heap block of its own when the arm assigns to the name
    /// the value is bound to.
    /// REQ-CG-0026, BUG-0272
    pub(super) fn own_reassigned_payload(
        &mut self,
        branch: &CaseBranch,
        mode: CaseMode,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        let (CaseMode::Dat, CaseBody::Block(body)) = (mode, &branch.body) else { return };
        let Pattern::Variant { payload, .. } = &branch.pattern else { return };
        let names = match payload {
            VariantPayload::Unit => Vec::new(),
            VariantPayload::Positional(bindings) => {
                bindings.iter().map(|item| &item.name).collect()
            }
            VariantPayload::Named(fields) => fields.iter().map(|item| &item.binding.name).collect(),
        };
        let mut assigned = Vec::new();
        collect_assignment_names(body, &mut assigned);
        for name in names.into_iter().filter(|name| assigned.contains(name)) {
            self.own_value(name, branch.span, instructions);
        }
    }

    fn own_value(
        &mut self,
        name: &str,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        if let Some(value) = self.provider.binding_value(name) {
            let owned = self.provider.own_heap_block(value, span, instructions);
            self.provider.set_binding_value(name, owned);
        }
    }
}
