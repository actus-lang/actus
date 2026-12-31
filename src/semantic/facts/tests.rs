//! Unit tests of the semantic facts entry point.

use super::{FactsUnavailable, SemanticFacts, TargetCapability, TargetPlatform};
use crate::ast::{Program, Role};
use crate::semantic::{AccessState, CleanupAction, OwnershipState, SemanticErrorKind};
use crate::target::{EntryContract, TargetSpec};

fn parse_program(source: &str) -> Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    crate::parser::parse(tokens).expect("source should parse")
}

fn linux() -> TargetSpec {
    TargetSpec::parse("x86_64-unknown-linux-gnu").expect("Linux target should parse")
}

fn collect(source: &str) -> SemanticFacts {
    SemanticFacts::collect(&parse_program(source), &linux()).expect("facts should be available")
}

#[test]
fn a_binding_reports_name_role_type_and_span() {
    let source = "verb main() -> Int { erg count: u32 = 7u32; return 0; }";
    let facts = collect(source);
    let binding = facts.bindings.iter().find(|fact| fact.name == "count").expect("binding fact");
    assert_eq!(binding.role, Role::Erg);
    assert_eq!(binding.type_name, "u32");
    assert_eq!(binding.ownership, OwnershipState::Active);
    assert_eq!(binding.access, AccessState::Mutable);
    assert!(source[binding.span.start..binding.span.end].starts_with("erg count"));
}

#[test]
fn a_moved_owner_reports_the_moved_state() {
    let facts = collect(
        "verb take(dat bytes: Buffer) { } verb main() -> Int { erg data = Buffer[2]; take(bytes: dat data); return 0; }",
    );
    let binding = facts.bindings.iter().find(|fact| fact.name == "data").expect("binding fact");
    assert_eq!(binding.ownership, OwnershipState::Moved);
}

#[test]
fn a_borrow_is_recorded_and_released_at_scope_end() {
    let facts = collect("verb main() -> Int { erg source = 1; abs view = ref source; return 0; }");
    let owner = facts.bindings.iter().find(|fact| fact.name == "source").expect("owner fact");
    let borrow = facts.borrows.first().expect("borrow fact");
    assert_eq!(borrow.owner, "source");
    assert!(
        facts
            .cleanup
            .iter()
            .any(|plan| plan.actions.contains(&CleanupAction::EndBorrow { borrow_id: borrow.id }))
    );
    assert_eq!(owner.access, AccessState::Mutable);
}

#[test]
fn an_exclusive_call_loan_is_recorded() {
    let facts = collect(
        "verb bump(ins value: Int) { value += 1; } verb main() -> Int { erg counter = 0; bump(value: ins counter); return 0; }",
    );
    let loan = facts.loans.first().expect("loan fact");
    assert_eq!((loan.owner.as_str(), loan.callee.as_str()), ("counter", "bump"));
    assert_eq!(loan.parameter, "value");
}

#[test]
fn a_scope_with_an_owner_has_a_cleanup_action() {
    let facts = collect("verb main() -> Int { erg bytes = Buffer[2]; return 0; }");
    let bytes = facts.bindings.iter().find(|fact| fact.name == "bytes").expect("binding fact");
    assert!(facts.cleanup.iter().any(|plan| {
        plan.actions.contains(&CleanupAction::DropBinding { binding_index: bytes.index })
    }));
}

#[test]
fn indexed_types_carry_their_bounds() {
    let facts = collect(
        "verb main() -> Int { erg bytes = Buffer[4]; erg cells: Array[u8, 3] = Array[u8, 3](); return 0; }",
    );
    let bytes = facts.bindings.iter().find(|fact| fact.name == "bytes").expect("buffer fact");
    assert_eq!(
        bytes.indexed.as_ref().map(|fact| fact.bounds.as_str()),
        Some("0 <= index < length")
    );
    let cells = facts.bindings.iter().find(|fact| fact.name == "cells").expect("array fact");
    let indexed = cells.indexed.as_ref().expect("array indexing");
    assert_eq!(indexed.capacity.as_deref(), Some("3"));
    assert_eq!(indexed.bounds, "0 <= index < 3");
}

#[test]
fn compiler_generated_bindings_are_excluded() {
    let source = "verb read(abs value: u32) -> Result[Int, Bool] { return Ok(value as Int); } verb next() -> Result[Int, Bool] { erg index: u32 = 41u32; return Ok(read(value: abs index)? + 1); } verb main() -> Int { return 0; }";
    let program = parse_program(source);
    let model = crate::semantic::analyze(&program).expect("program should analyze");
    assert!(model.bindings.iter().any(|binding| binding.name.starts_with("__actus_generated_")));
    let facts = SemanticFacts::collect(&program, &linux()).expect("facts should be available");
    assert!(facts.bindings.iter().any(|fact| fact.name == "index"));
    assert!(facts.bindings.iter().all(|fact| !fact.name.starts_with("__actus_generated_")));
}

/// REQ-OWN-0066
#[test]
fn a_binding_that_the_program_declares_is_a_fact_whatever_its_name() {
    let facts =
        collect("verb main() -> Int { erg __actus_generated_9 = 4; return __actus_generated_9; }");
    assert!(facts.bindings.iter().any(|fact| fact.name == "__actus_generated_9"));
}

#[test]
fn declarations_report_activity_for_the_target() {
    let facts = collect(
        "meta target(\"windows\") verb only_windows() -> Int { return 0; } verb main() -> Int { return 0; }",
    );
    let active = |name: &str| {
        facts.declarations.iter().find(|fact| fact.name == name).expect("declaration").active
    };
    assert!(!active("only_windows"));
    assert!(active("main"));
}

#[test]
fn target_facts_describe_the_hosted_linux_target() {
    let facts = collect("verb main() -> Int { return 0; }");
    assert_eq!(facts.target.triple, "x86_64-unknown-linux-gnu");
    assert_eq!(facts.target.entry_contract, EntryContract::Hosted);
    assert_eq!(facts.target.platform, TargetPlatform::Unix);
    assert!(facts.target.capabilities.contains(&TargetCapability::HostedRuntime));
}

#[test]
fn a_target_the_filter_rejects_has_no_facts() {
    let program = parse_program(
        "meta capability(\"windows.file_identity\") verb inspect() -> Int { return 0; }",
    );
    let outcome = SemanticFacts::collect(&program, &linux());
    assert!(matches!(
        outcome,
        Err(FactsUnavailable::TargetFilter(error))
            if matches!(error.kind, SemanticErrorKind::UnsupportedCapability { .. })
    ));
}

#[test]
fn a_program_the_analyzer_rejects_has_no_facts() {
    let program = parse_program("verb main() -> Int { return missing; }");
    assert!(matches!(
        SemanticFacts::collect(&program, &linux()),
        Err(FactsUnavailable::Analysis(_))
    ));
}

#[test]
fn facts_split_by_file_keep_spans_relative_to_their_file() {
    let first = "verb one() -> Int { erg left: u32 = 1u32; return 0; }\n";
    let second = "verb two() -> Int { erg right: u32 = 2u32; return 0; }\n";
    let facts = collect(&format!("{first}{second}"));
    let boundary = first.len();
    let locate = |span: crate::lexer::SourceSpan| {
        Some(if span.start < boundary { (1u8, 0) } else { (2u8, boundary) })
    };
    let files = facts.split_by_file(locate);
    assert_eq!(files.iter().map(|(key, _)| *key).collect::<Vec<_>>(), [1, 2]);
    for ((_, part), (source, name)) in files.iter().zip([(first, "left"), (second, "right")]) {
        let binding = part.bindings.iter().find(|fact| fact.name == name).expect("binding");
        assert_eq!(part.bindings.len(), 1);
        assert!(source[binding.span.start..binding.span.end].starts_with(&format!("erg {name}")));
        assert_eq!(part.declarations.len(), 1);
        assert_eq!(part.target, facts.target);
    }
}

#[test]
fn a_binding_fact_carries_its_history_and_the_split_rebases_it() {
    let first = "verb one() -> Int { return 0; }\n";
    let second = "verb take(dat bytes: Buffer) { }\nverb two() -> Int { erg data = Buffer[2]; take(bytes: dat data); return 0; }\n";
    let facts = collect(&format!("{first}{second}"));
    let boundary = first.len();
    let locate = |span: crate::lexer::SourceSpan| {
        Some(if span.start < boundary { (1u8, 0) } else { (2u8, boundary) })
    };
    let (_, part) =
        facts.split_by_file(locate).into_iter().find(|(key, _)| *key == 2).expect("file");
    let data = part.bindings.iter().find(|fact| fact.name == "data").expect("binding fact");
    let [moved] = data.history.as_slice() else { panic!("one event: {:?}", data.history) };
    assert_eq!(moved.ownership_after, OwnershipState::Moved);
    assert!(second[moved.span.start..moved.span.end].starts_with("data"));
    assert_eq!(
        data.state_at(second.find("take(bytes").expect("call")).ownership,
        OwnershipState::Active
    );
    assert_eq!(data.state_at(second.len()).ownership, OwnershipState::Moved);
}
