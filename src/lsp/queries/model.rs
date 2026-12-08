use serde_json::{Value, json};

use super::cancellation::CancellationToken;
use super::documents::DocumentStore;
use super::masking::mask;
use super::position::{LineIndex, LspRange};
use super::query_cache::ParseSnapshot;
use crate::ast::{LimitlessScope, VerbContract, VerbContractSectionKind};
use crate::lexer::SourceSpan;
use crate::semantic::{
    AccessState, ArgumentRoleFact, ArgumentRoleSource, BindingFact, BorrowRecord, CleanupAction,
    ConditionalFact, DeclarationFact, ExclusiveLoan, LiteralFact, OwnershipState, PackFact,
    ScopeCleanup, SemanticFacts, SerializationFact, SerializationSectionFact, TargetFacts,
    TargetPlatform, layout_endianness_label,
};
use crate::target::{EntryContract, TargetSpec};

/// Builds the compiler-owned semantic snapshot exposed by `actus/semanticModel`.
pub(super) fn query(
    uri: &str,
    source: &str,
    store: &DocumentStore,
    target: &TargetSpec,
    cancellation: Option<&CancellationToken>,
) -> Value {
    if cancellation.is_some_and(CancellationToken::checkpoint) {
        return json!({"state":"partial","reason":"canceled","facts":[]});
    }
    let version = store.get(uri).map(|document| document.version).unwrap_or_default();
    let target_name = target.triple().to_string();
    if let Some(result) = store.cached_semantic(uri, &target_name, version) {
        return result;
    }
    let Some(ParseSnapshot::Valid(program)) = store.parse_snapshot(uri) else {
        return json!({"state":"invalid","facts":[]});
    };
    if cancellation.is_some_and(CancellationToken::checkpoint) {
        return json!({"state":"partial","reason":"canceled","facts":[]});
    }
    let facts = match document_facts(uri, store, target, &program) {
        Ok(facts) => facts,
        Err(reason) => {
            let mut result = json!({"state":"invalid","facts":[]});
            if let Some(reason) = reason {
                result["reason"] = json!(reason);
            }
            return result;
        }
    };
    if cancellation.is_some_and(CancellationToken::checkpoint) {
        return json!({"state":"partial","reason":"canceled","facts":[]});
    }
    let index = LineIndex::new(source);
    let result = json!({
        "state": "available",
        "document": {"uri": uri, "version": store.get(uri).map(|document| document.version)},
        "target": target_capabilities(&facts.target),
        "bindings": bindings(source, &index, &facts.bindings),
        "argumentRoles": argument_roles(source, &index, &facts.argument_roles),
        "borrows": borrows(source, &index, &facts.borrows),
        "loans": loans(source, &index, &facts.loans),
        "cleanup": cleanup(source, &index, &facts.cleanup),
        "literals": literals(source, &index, &facts.literals),
        "conditionals": conditionals(source, &index, &facts.conditionals),
        "packs": packs(source, &index, &facts.packs),
        "serializations": serializations(source, &index, &facts.serializations),
        "declarations": declarations(source, &index, &facts.declarations),
    });
    store.cache_semantic(uri, &target_name, version, result.clone());
    result
}

/// The facts of the document: those of its file in the analysis of its
/// package, the one `actus check` runs (BUG-0181), or those of the document
/// alone when it is not part of a package. The error is the reason a package
/// that does not check has no facts.
fn document_facts(
    uri: &str,
    store: &DocumentStore,
    target: &TargetSpec,
    program: &crate::ast::Program,
) -> Result<SemanticFacts, Option<String>> {
    match store.package_analysis(uri, target, program) {
        Some(analysis) => analysis.document_facts().map_err(Some),
        None => SemanticFacts::collect(program, target).map_err(|_| None),
    }
}

fn argument_roles(source: &str, index: &LineIndex, facts: &[ArgumentRoleFact]) -> Vec<Value> {
    facts
        .iter()
        .map(|fact| {
            json!({
                "callee": fact.callee,
                "parameter": fact.parameter,
                "role": role_name(&fact.role),
                "source": match fact.source {
                    ArgumentRoleSource::Explicit => "explicit",
                    ArgumentRoleSource::Inferred => "inferred",
                },
                "callRange": span_range(source, index, fact.call_span),
                "argumentRange": span_range(source, index, fact.argument_span),
            })
        })
        .collect()
}

fn literals(source: &str, index: &LineIndex, facts: &[LiteralFact]) -> Vec<Value> {
    facts
        .iter()
        .map(|fact| {
            json!({
                "kind": fact.kind,
                "value": fact.value,
                "suffix": fact.suffix,
                "type": fact.type_name,
                "range": span_range(source, index, fact.span),
            })
        })
        .collect()
}

fn conditionals(source: &str, index: &LineIndex, facts: &[ConditionalFact]) -> Vec<Value> {
    facts
        .iter()
        .map(|fact| {
            json!({
                "range": span_range(source, index, fact.span),
                "condition": {
                    "type": fact.condition_type,
                    "range": span_range(source, index, fact.condition_span),
                },
                "thenType": fact.then_type,
                "elseType": fact.else_type,
            })
        })
        .collect()
}

fn bindings(source: &str, index: &LineIndex, facts: &[BindingFact]) -> Vec<Value> {
    facts
        .iter()
        .map(|fact| {
            let mut result = json!({
                "index": fact.index,
                "name": fact.name,
                "role": role_name(&fact.role),
                "type": fact.type_name,
                "ownership": ownership_name(&fact.ownership),
                "access": access_name(&fact.access),
                "range": source_range(source, index, fact.span),
                "scalar": fact.scalar,
                "history": super::history::events_json(source, index, &fact.history),
            });
            if let Some(indexed) = &fact.indexed {
                result["indexed"] = indexed_type_value(indexed);
            }
            result
        })
        .collect()
}

fn indexed_type_value(indexed: &crate::semantic::IndexedTypeFact) -> Value {
    match &indexed.capacity {
        None => json!({
            "elementType": indexed.element_type,
            "bounds": indexed.bounds,
            "outOfBounds": indexed.out_of_bounds,
        }),
        Some(capacity) => json!({
            "elementType": indexed.element_type,
            "capacity": capacity,
            "bounds": indexed.bounds,
            "outOfBounds": indexed.out_of_bounds,
        }),
    }
}

fn borrows(source: &str, index: &LineIndex, records: &[BorrowRecord]) -> Vec<Value> {
    records
        .iter()
        .map(|borrow| {
            json!({
                "id": borrow.id,
                "owner": borrow.owner,
                "field": borrow.field,
                "scopeDepth": borrow.scope_depth,
                "originRange": span_range(source, index, borrow.origin_span),
            })
        })
        .collect()
}

fn loans(source: &str, index: &LineIndex, records: &[ExclusiveLoan]) -> Vec<Value> {
    records
        .iter()
        .map(|loan| {
            json!({
                "id": loan.id,
                "owner": loan.owner,
                "callee": loan.callee,
                "parameter": loan.parameter,
                "originRange": span_range(source, index, loan.origin_span),
            })
        })
        .collect()
}

fn cleanup(source: &str, index: &LineIndex, plans: &[ScopeCleanup]) -> Vec<Value> {
    plans
        .iter()
        .map(|plan| {
            json!({
                "depth": plan.depth,
                "range": span_range(source, index, plan.span),
                "actions": plan.actions.iter().map(cleanup_action).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn cleanup_action(action: &CleanupAction) -> Value {
    match action {
        CleanupAction::EndBorrow { borrow_id } => json!({"kind":"endBorrow","borrowId":borrow_id}),
        CleanupAction::DropBinding { binding_index } => {
            json!({"kind":"dropBinding","bindingIndex":binding_index})
        }
        CleanupAction::DropRemainingFields { binding_index, moved_fields: moved } => json!({
            "kind":"dropRemainingFields", "bindingIndex":binding_index, "movedFields":moved }),
        CleanupAction::ResetArena { binding_index } => {
            json!({"kind":"resetArena","bindingIndex":binding_index})
        }
        CleanupAction::DropPayloadField { binding_index, enum_name, variant, field } => json!({
            "kind":"dropPayloadField", "bindingIndex":binding_index,
            "enum":enum_name, "variant":variant, "field":field,
        }),
        CleanupAction::ReleaseHeldValue { binding_index, fresh_branches } => json!({
            "kind":"releaseHeldValue", "bindingIndex":binding_index,
            "conditional":!fresh_branches.is_empty(),
        }),
    }
}

fn packs(source: &str, index: &LineIndex, facts: &[PackFact]) -> Vec<Value> {
    facts
        .iter()
        .map(|pack| {
            json!({
                "name": pack.name,
                "storage": pack.storage,
                "storageBits": pack.storage_bits,
                "storageBytes": pack.storage_bytes,
                "storageCapacity": pack.storage_capacity,
                "layout": layout_endianness_label(pack.endianness),
                "range": span_range(source, index, pack.span),
                "fields": pack.fields.iter().map(|field| {
                    let mask_value = field.width.and_then(|value| (value <= 128).then(|| mask(value as u8)));
                    json!({"name":field.name,"role":role_name(&field.role),"type":field.type_name,"elementType":field.element_type,"count":field.count,"offset":field.offset,"offsetName":field.offset_name,"width":field.width,"mask":mask_value,"range":span_range(source,index,field.span)})
                }).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn serializations(source: &str, index: &LineIndex, facts: &[SerializationFact]) -> Vec<Value> {
    facts
        .iter()
        .map(|contract| {
            json!({
                "name": contract.name,
                "sourceType": contract.source_type,
                "endianness": layout_endianness_label(contract.endianness),
                "range": span_range(source, index, contract.span),
                "sections": contract.sections.iter().map(|section| match section {
                    SerializationSectionFact::Version { type_name, offset, span } => json!({
                        "kind": "version",
                        "type": type_name,
                        "offset": offset,
                        "range": span_range(source, index, *span),
                    }),
                    SerializationSectionFact::Payload { offset, length, span } => json!({
                        "kind": "payload",
                        "offset": offset,
                        "length": length,
                        "range": span_range(source, index, *span),
                    }),
                    SerializationSectionFact::Checksum { start, end, offset, span } => json!({
                        "kind": "checksum",
                        "start": start,
                        "end": end,
                        "offset": offset,
                        "range": span_range(source, index, *span),
                    }),
                }).collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn declarations(source: &str, index: &LineIndex, facts: &[DeclarationFact]) -> Vec<Value> {
    facts
        .iter()
        .map(|fact| {
            let limitless = fact.limitless.map(|scope| match scope {
                LimitlessScope::File => "file",
                LimitlessScope::Verb => "verb",
            });
            json!({"name":fact.name,"active":fact.active,"limitless":limitless,"contract":contract_value(fact.contract.as_ref(), source, index),"range":span_range(source,index,fact.span)})
        })
        .collect()
}

fn contract_value(contract: Option<&VerbContract>, source: &str, index: &LineIndex) -> Value {
    let Some(contract) = contract else { return Value::Null };
    json!({
        "range": span_range(source, index, contract.span),
        "sections": contract.sections.iter().map(|section| json!({
            "kind": contract_section_name(section.kind),
            "text": section.text,
            "range": span_range(source, index, section.span),
        })).collect::<Vec<_>>(),
    })
}

fn contract_section_name(kind: VerbContractSectionKind) -> &'static str {
    match kind {
        VerbContractSectionKind::Purpose => "purpose",
        VerbContractSectionKind::Inputs => "inputs",
        VerbContractSectionKind::Outputs => "outputs",
        VerbContractSectionKind::Ownership => "ownership",
        VerbContractSectionKind::Invariants => "invariants",
        VerbContractSectionKind::Errors => "errors",
        VerbContractSectionKind::SideEffects => "side_effects",
        VerbContractSectionKind::Abi => "abi",
    }
}

fn target_capabilities(target: &TargetFacts) -> Value {
    json!({
        "triple": target.triple,
        "architecture": target.architecture,
        "pointerWidth": target.pointer_width,
        "endianness": target.endianness,
        "objectFormat": target.object_format,
        "entryContract": match target.entry_contract {
            EntryContract::Hosted => "hosted",
            EntryContract::Freestanding => "freestanding",
        },
        "platform": match target.platform {
            TargetPlatform::Windows => "windows",
            TargetPlatform::Unix => "unix",
        },
        "capabilities": target.capabilities.iter().map(|capability| capability.label()).collect::<Vec<_>>(),
    })
}

pub(super) fn source_range(source: &str, index: &LineIndex, span: SourceSpan) -> LspRange {
    let start = index.position(source, span.start.min(source.len()));
    let end = index.position(source, span.end.min(source.len()).max(span.start.min(source.len())));
    LspRange { start, end }
}

fn span_range(source: &str, index: &LineIndex, span: SourceSpan) -> Value {
    let range = source_range(source, index, span);
    json!({"startByte":span.start,"endByte":span.end,"range":range})
}

fn role_name(role: &crate::ast::Role) -> &'static str {
    match role {
        crate::ast::Role::Erg => "erg",
        crate::ast::Role::Abs => "abs",
        crate::ast::Role::Dat => "dat",
        crate::ast::Role::Ins => "ins",
    }
}

pub(super) fn ownership_name(state: &OwnershipState) -> Value {
    match state {
        OwnershipState::Active => json!("Active"),
        OwnershipState::Moved => json!("Moved"),
        OwnershipState::Dropped => json!("Dropped"),
        OwnershipState::PartiallyMoved { fields } => {
            json!({"state":"PartiallyMoved","fields":fields})
        }
    }
}

pub(super) fn access_name(state: &AccessState) -> Value {
    match state {
        AccessState::Mutable => json!("Mutable"),
        AccessState::Frozen { borrow_ids } => json!({"state":"Frozen","borrowIds":borrow_ids}),
        AccessState::Suspended { loan_id } => json!({"state":"Suspended","loanId":loan_id}),
    }
}
