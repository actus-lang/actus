use crate::ast::BuiltinType;
use crate::lexer::SourceSpan;
use crate::semantic::{CleanupAction, LoopExitKind, SemanticModel};
use std::collections::HashSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LoweredCleanupInstruction {
    EndBorrow {
        borrow_id: usize,
    },
    DropPayloadField {
        binding_index: usize,
        name: String,
        enum_name: String,
        variant: String,
        field: String,
    },
    DropBinding {
        binding_index: usize,
        name: String,
    },
    DropBindingFields {
        binding_index: usize,
        name: String,
        moved_fields: Vec<String>,
    },
    ResetArena {
        binding_index: usize,
        name: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoweredCleanupPlan {
    pub depth: usize,
    pub span: SourceSpan,
    pub instructions: Vec<LoweredCleanupInstruction>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoweredUnwindPlan {
    pub span: SourceSpan,
    pub scopes: Vec<LoweredCleanupPlan>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoweredLoopUnwindPlan {
    pub span: SourceSpan,
    pub kind: LoopExitKind,
    pub scopes: Vec<LoweredCleanupPlan>,
}

#[cfg(feature = "cranelift")]
pub(super) struct LoweredCleanupSchedule {
    scopes: Vec<LoweredCleanupPlan>,
    returns: Vec<LoweredUnwindPlan>,
    loops: Vec<LoweredLoopUnwindPlan>,
    resolved_plans: Vec<crate::codegen::BackendCleanupPlan>,
}

#[cfg(feature = "cranelift")]
impl LoweredCleanupSchedule {
    pub(super) fn from_model(model: &SemanticModel) -> Self {
        Self {
            scopes: lower_cleanup_plans(model),
            returns: lower_return_unwind_plans(model),
            loops: lower_loop_unwind_plans(model),
            resolved_plans: Vec::new(),
        }
    }

    pub(super) fn attach_resolved_plans(
        &mut self,
        resolved_plans: Vec<crate::codegen::BackendCleanupPlan>,
    ) {
        self.resolved_plans = resolved_plans;
    }

    pub(super) fn resolved_plan(
        &self,
        plan: &LoweredCleanupPlan,
    ) -> Option<&crate::codegen::BackendCleanupPlan> {
        self.resolved_plans
            .iter()
            .find(|resolved| resolved.span == plan.span && resolved.actions == plan.instructions)
    }

    pub(super) fn scope(&self, span: SourceSpan) -> Option<&LoweredCleanupPlan> {
        self.scopes.iter().find(|plan| plan.span == span)
    }

    pub(super) fn return_plan(&self, span: SourceSpan) -> Option<&LoweredUnwindPlan> {
        self.returns
            .iter()
            .find(|plan| plan.span == span)
            .or_else(|| self.returns.iter().find(|plan| plan.span.start == span.start))
    }

    pub(super) fn loop_plan(
        &self,
        span: SourceSpan,
        kind: &LoopExitKind,
    ) -> Option<&LoweredLoopUnwindPlan> {
        self.loops.iter().find(|plan| plan.span == span && &plan.kind == kind)
    }
}

/// REQ-CG-0001: lowers each cleanup plan of the analyzer without changing its order.
/// REQ-CG-0007: a lowered list names its bindings by index, never by name.
pub fn lower_cleanup_plans(model: &SemanticModel) -> Vec<LoweredCleanupPlan> {
    model.cleanup_plans.iter().map(|scope| lower_scope(scope, model)).collect()
}

pub fn lower_return_unwind_plans(model: &SemanticModel) -> Vec<LoweredUnwindPlan> {
    model
        .return_unwind_plans
        .iter()
        .map(|plan| LoweredUnwindPlan {
            span: plan.span,
            scopes: plan.scopes.iter().map(|scope| lower_scope(scope, model)).collect(),
        })
        .collect()
}

pub fn lower_loop_unwind_plans(model: &SemanticModel) -> Vec<LoweredLoopUnwindPlan> {
    model
        .loop_unwind_plans
        .iter()
        .map(|plan| LoweredLoopUnwindPlan {
            span: plan.span,
            kind: plan.kind.clone(),
            scopes: plan.scopes.iter().map(|scope| lower_scope(scope, model)).collect(),
        })
        .collect()
}

pub(super) fn cleanup_bridge_descriptor(
    action: &LoweredCleanupInstruction,
    model: &SemanticModel,
) -> Option<crate::codegen::BackendCleanupBridgeDescriptor> {
    let binding_index = match action {
        LoweredCleanupInstruction::DropBinding { binding_index, .. }
        | LoweredCleanupInstruction::DropBindingFields { binding_index, .. } => *binding_index,
        LoweredCleanupInstruction::EndBorrow { .. }
        | LoweredCleanupInstruction::DropPayloadField { .. }
        | LoweredCleanupInstruction::ResetArena { .. } => return None,
    };
    let binding = model.bindings.get(binding_index)?;
    if binding.ty == Some(BuiltinType::Buffer) {
        return Some(crate::codegen::BackendCleanupBridgeDescriptor {
            bridge: crate::codegen::BackendCleanupBridge::BufferDrop,
            argument: crate::codegen::BackendCleanupArgument::Value,
            result: crate::codegen::BackendCleanupResult::Ignored,
        });
    }
    let type_name = model.binding_type_names.get(&binding_index)?;
    if type_name.name == "Region" {
        return Some(crate::codegen::BackendCleanupBridgeDescriptor {
            bridge: crate::codegen::BackendCleanupBridge::RegionDrop,
            argument: crate::codegen::BackendCleanupArgument::Address,
            result: crate::codegen::BackendCleanupResult::Status,
        });
    }
    None
}

pub(crate) fn lower_explicit_drop(
    binding_index: usize,
    moved_fields: &[String],
    model: &SemanticModel,
) -> Option<LoweredCleanupInstruction> {
    let binding = model.bindings.get(binding_index)?;
    if moved_fields.is_empty() {
        return Some(lower_binding_drop(binding_index, model));
    }
    Some(LoweredCleanupInstruction::DropBindingFields {
        binding_index,
        name: binding.name.clone(),
        moved_fields: moved_fields.to_vec(),
    })
}

pub(super) fn validate_cleanup_plans(model: &SemanticModel) -> Result<(), String> {
    for plan in &model.cleanup_plans {
        validate_scope(plan, model)?;
    }
    for plan in &model.return_unwind_plans {
        for scope in &plan.scopes {
            validate_scope(scope, model)?;
        }
    }
    for plan in &model.loop_unwind_plans {
        for scope in &plan.scopes {
            validate_scope(scope, model)?;
        }
    }
    Ok(())
}

fn validate_scope(
    scope: &crate::semantic::ScopeCleanup,
    model: &SemanticModel,
) -> Result<(), String> {
    let mut state = CleanupValidationState::default();
    for action in &scope.actions {
        validate_cleanup_action(action, model, &mut state)?;
    }
    Ok(())
}

#[derive(Default)]
struct CleanupValidationState {
    bindings: HashSet<usize>,
    borrows: HashSet<usize>,
    payload_fields: HashSet<(usize, String)>,
}

fn validate_cleanup_action(
    action: &CleanupAction,
    model: &SemanticModel,
    state: &mut CleanupValidationState,
) -> Result<(), String> {
    match action {
        CleanupAction::EndBorrow { borrow_id } => validate_borrow(*borrow_id, model, state),
        CleanupAction::DropBinding { binding_index }
        | CleanupAction::DropRemainingFields { binding_index, .. } => {
            validate_binding(*binding_index, model, &mut state.bindings)
        }
        CleanupAction::DropPayloadField { binding_index, field, .. } => {
            validate_payload_field(*binding_index, field, model, &mut state.payload_fields)
        }
        CleanupAction::ResetArena { binding_index } => validate_arena(*binding_index, model),
    }
}

fn validate_borrow(
    borrow_id: usize,
    model: &SemanticModel,
    state: &mut CleanupValidationState,
) -> Result<(), String> {
    if !state.borrows.insert(borrow_id) {
        return Err(format!("cleanup repeats borrow `{borrow_id}`"));
    }
    if !model.borrows.iter().any(|borrow| borrow.id == borrow_id) {
        return Err(format!("cleanup references unknown borrow `{borrow_id}`"));
    }
    Ok(())
}

fn validate_binding(
    binding_index: usize,
    model: &SemanticModel,
    bindings: &mut HashSet<usize>,
) -> Result<(), String> {
    if binding_index >= model.bindings.len() {
        return Err(format!("cleanup references invalid binding `{binding_index}`"));
    }
    if !bindings.insert(binding_index) {
        return Err(format!("cleanup repeats binding `{binding_index}`"));
    }
    Ok(())
}

fn validate_payload_field(
    binding_index: usize,
    field: &str,
    model: &SemanticModel,
    payload_fields: &mut HashSet<(usize, String)>,
) -> Result<(), String> {
    if binding_index >= model.bindings.len() {
        return Err(format!("cleanup references invalid binding `{binding_index}`"));
    }
    if !payload_fields.insert((binding_index, field.to_owned())) {
        return Err(format!("cleanup repeats payload field `{field}`"));
    }
    Ok(())
}

fn validate_arena(binding_index: usize, model: &SemanticModel) -> Result<(), String> {
    if binding_index >= model.bindings.len() {
        return Err(format!("cleanup references invalid arena `{binding_index}`"));
    }
    Ok(())
}

fn lower_scope(scope: &crate::semantic::ScopeCleanup, model: &SemanticModel) -> LoweredCleanupPlan {
    LoweredCleanupPlan {
        depth: scope.depth,
        span: scope.span,
        instructions: scope.actions.iter().map(|action| lower_action(action, model)).collect(),
    }
}

fn lower_action(action: &CleanupAction, model: &SemanticModel) -> LoweredCleanupInstruction {
    match action {
        CleanupAction::EndBorrow { borrow_id } => {
            LoweredCleanupInstruction::EndBorrow { borrow_id: *borrow_id }
        }
        CleanupAction::DropPayloadField { binding_index, enum_name, variant, field } => {
            LoweredCleanupInstruction::DropPayloadField {
                binding_index: *binding_index,
                name: model.bindings[*binding_index].name.clone(),
                enum_name: enum_name.clone(),
                variant: variant.clone(),
                field: field.clone(),
            }
        }
        CleanupAction::DropBinding { binding_index } => lower_binding_drop(*binding_index, model),
        CleanupAction::DropRemainingFields { binding_index, moved_fields } => {
            LoweredCleanupInstruction::DropBindingFields {
                binding_index: *binding_index,
                name: model.bindings[*binding_index].name.clone(),
                moved_fields: moved_fields.clone(),
            }
        }
        CleanupAction::ResetArena { binding_index } => LoweredCleanupInstruction::ResetArena {
            binding_index: *binding_index,
            name: model.bindings[*binding_index].name.clone(),
        },
    }
}

fn lower_binding_drop(binding_index: usize, model: &SemanticModel) -> LoweredCleanupInstruction {
    let binding = &model.bindings[binding_index];
    match &binding.ownership {
        crate::semantic::OwnershipState::PartiallyMoved { fields } => {
            LoweredCleanupInstruction::DropBindingFields {
                binding_index,
                name: binding.name.clone(),
                moved_fields: fields.clone(),
            }
        }
        _ => LoweredCleanupInstruction::DropBinding { binding_index, name: binding.name.clone() },
    }
}

#[cfg(test)]
mod tests {
    use super::validate_cleanup_plans;
    use crate::lexer::SourceSpan;
    use crate::semantic::{CleanupAction, ScopeCleanup, SemanticModel};

    fn model_with(action: CleanupAction) -> SemanticModel {
        SemanticModel {
            bindings: Vec::new(),
            history: Default::default(),
            borrows: Vec::new(),
            exclusive_loans: Vec::new(),
            expression_origins: Vec::new(),
            argument_roles: Vec::new(),
            cleanup_plans: vec![ScopeCleanup {
                depth: 1,
                span: SourceSpan::new(0, 1),
                actions: vec![action],
            }],
            explicit_drops: Vec::new(),
            replacement_drops: Vec::new(),
            place_replacements: Vec::new(),
            temporary_releases: Vec::new(),
            verb_cleanups: Vec::new(),
            return_unwind_plans: Vec::new(),
            loop_unwind_plans: Vec::new(),
            generic_instances: Vec::new(),
            pack_layouts: Vec::new(),
            serialization_contracts: Vec::new(),
            reachable_performances: Vec::new(),
            dynamic_roles: Vec::new(),
            drop_types: Vec::new(),
            binding_type_names: std::collections::HashMap::new(),
            arena_provenance: std::collections::HashMap::new(),
            literal_facts: Vec::new(),
            conditional_facts: Vec::new(),
            receiver_calls: Vec::new(),
        }
    }

    #[test]
    fn rejects_cleanup_actions_with_unknown_references() {
        let binding = model_with(CleanupAction::DropBinding { binding_index: 0 });
        let borrow = model_with(CleanupAction::EndBorrow { borrow_id: 0 });

        assert!(validate_cleanup_plans(&binding).is_err());
        assert!(validate_cleanup_plans(&borrow).is_err());
    }

    #[test]
    fn rejects_duplicate_cleanup_actions_in_one_scope() {
        let model = SemanticModel {
            bindings: vec![crate::semantic::Binding {
                name: "value".to_owned(),
                role: crate::ast::Role::Erg,
                ty: Some(crate::ast::BuiltinType::Int),
                span: crate::lexer::SourceSpan::new(0, 1),
                ownership: crate::semantic::OwnershipState::Active,
                access: crate::semantic::AccessState::Mutable,
            }],
            history: Default::default(),
            borrows: Vec::new(),
            exclusive_loans: Vec::new(),
            expression_origins: Vec::new(),
            argument_roles: Vec::new(),
            cleanup_plans: vec![ScopeCleanup {
                depth: 1,
                span: SourceSpan::new(0, 1),
                actions: vec![
                    CleanupAction::DropBinding { binding_index: 0 },
                    CleanupAction::DropBinding { binding_index: 0 },
                ],
            }],
            explicit_drops: Vec::new(),
            replacement_drops: Vec::new(),
            place_replacements: Vec::new(),
            temporary_releases: Vec::new(),
            verb_cleanups: Vec::new(),
            return_unwind_plans: Vec::new(),
            loop_unwind_plans: Vec::new(),
            generic_instances: Vec::new(),
            pack_layouts: Vec::new(),
            serialization_contracts: Vec::new(),
            reachable_performances: Vec::new(),
            dynamic_roles: Vec::new(),
            drop_types: Vec::new(),
            binding_type_names: std::collections::HashMap::new(),
            arena_provenance: std::collections::HashMap::new(),
            literal_facts: Vec::new(),
            conditional_facts: Vec::new(),
            receiver_calls: Vec::new(),
        };

        assert!(validate_cleanup_plans(&model).is_err());
    }
}
