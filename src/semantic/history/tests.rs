//! Unit tests of the ownership history (ADR-0128): what each construct
//! records, the state at a place, and the agreement with the model.

use crate::semantic::errors::BranchConstruct;
use crate::semantic::{
    AccessState, OwnershipCause, OwnershipEventKind, OwnershipState, SemanticModel, analyze,
};

const PRELUDE: &str = "verb take(dat bytes: Buffer) {\n}\nverb observe(abs bytes: Buffer) {\n}\n";

fn analyzed(source: &str) -> SemanticModel {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = crate::parser::parse(tokens).expect("source should parse");
    analyze(&program).expect("source should analyze")
}

fn binding_index(model: &SemanticModel, name: &str) -> usize {
    model.bindings.iter().position(|binding| binding.name == name).expect("binding")
}

/// The byte offset of the first occurrence of `marker` in `source`.
fn offset(source: &str, marker: &str) -> usize {
    source.find(marker).unwrap_or_else(|| panic!("`{marker}` is not in the source"))
}

fn kinds(model: &SemanticModel, name: &str) -> Vec<OwnershipEventKind> {
    let index = binding_index(model, name);
    model.history.events(index).iter().map(|event| event.kind).collect()
}

const BRANCHES: &str = "verb main(abs flag: Bool) -> Int {\n    erg data = Buffer[2];\n    if flag {\n        take(bytes: dat data);\n        return 0;\n    } else {\n        observe(bytes: abs data);\n    }\n    return 1;\n}\n";

/// REQ-OWN-0077
#[test]
fn the_else_branch_sees_the_owner_the_then_branch_moved() {
    let source = format!("{PRELUDE}{BRANCHES}");
    let model = analyzed(&source);
    let data = binding_index(&model, "data");
    let history = &model.history;
    let before = history.state_at(data, offset(&source, "if flag"));
    assert_eq!((before.ownership, before.event), (OwnershipState::Active, None));
    let in_then = history.state_at(data, offset(&source, "return 0;"));
    assert_eq!(in_then.ownership, OwnershipState::Moved);
    let in_else = history.state_at(data, offset(&source, "observe(bytes: abs data)"));
    assert_eq!(in_else.ownership, OwnershipState::Active, "the else branch runs before no move");
    let restored = in_else.event.expect("the branch start restores the state");
    assert_eq!(restored.kind, OwnershipEventKind::Restored);
    assert_eq!(restored.cause, OwnershipCause::BranchStart(BranchConstruct::If));
    let after = history.state_at(data, offset(&source, "return 1;"));
    assert_eq!(after.ownership, OwnershipState::Active, "the path that moved it left the verb");
}

/// REQ-OWN-0073
#[test]
fn a_dat_argument_records_its_callee_and_parameter() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg data = Buffer[2];\n    take(bytes: dat data);\n    return 0;\n}}\n"
    );
    let model = analyzed(&source);
    let events = model.history.events(binding_index(&model, "data"));
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, OwnershipEventKind::Moved);
    assert_eq!(events[0].ownership_after, OwnershipState::Moved);
    assert_eq!(
        events[0].cause,
        OwnershipCause::DatArgument { callee: "take".to_owned(), parameter: "bytes".to_owned() }
    );
    let argument = offset(&source, "data);\n    return");
    assert_eq!(events[0].span.start, argument);
}

/// REQ-OWN-0073
#[test]
fn an_explicit_drop_is_recorded() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg first = Buffer[2];\n    drop(first);\n    return 0;\n}}\n"
    );
    let model = analyzed(&source);
    assert_eq!(kinds(&model, "first"), [OwnershipEventKind::Dropped]);
    let first = model.history.events(binding_index(&model, "first"));
    assert_eq!(first[0].cause, OwnershipCause::ExplicitDrop);
    assert_eq!(first[0].ownership_after, OwnershipState::Dropped);
}

/// REQ-OWN-0073
#[test]
fn a_field_moved_out_and_assigned_again_is_a_partial_move_then_a_reinitialization() {
    let source = "struct Cfg { erg a: Buffer, erg b: Buffer, }\nverb sink(dat x: Buffer) { drop(x); }\nverb main() -> Int {\n    erg c: Cfg = Cfg { a: Buffer[1], b: Buffer[1], };\n    sink(x: dat c.b);\n    c.b = Buffer[4];\n    return 0;\n}\n";
    let model = analyzed(source);
    assert_eq!(kinds(&model, "c"), [OwnershipEventKind::Moved, OwnershipEventKind::Reinitialized]);
    let events = model.history.events(binding_index(&model, "c"));
    assert_eq!(
        events[0].ownership_after,
        OwnershipState::PartiallyMoved { fields: vec!["b".to_owned()] }
    );
    assert_eq!(events[1].ownership_after, OwnershipState::Active);
    assert_eq!(events[1].cause, OwnershipCause::FieldAssignment { field: "b".to_owned() });
}

/// REQ-OWN-0049, REQ-CLEAN-0055, REQ-OWN-0077
#[test]
fn an_assignment_to_a_moved_binding_is_a_reinitialization_without_a_drop() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg data = Buffer[2];\n    take(bytes: dat data);\n    data = Buffer[4];\n    return 0;\n}}\n"
    );
    let model = analyzed(&source);
    let data = binding_index(&model, "data");
    assert_eq!(
        kinds(&model, "data"),
        [OwnershipEventKind::Moved, OwnershipEventKind::Reinitialized]
    );
    let events = model.history.events(data);
    assert_eq!(events[1].ownership_after, OwnershipState::Active);
    assert_eq!(events[1].cause, OwnershipCause::Assignment);
    let before = model.history.state_at(data, offset(&source, "data = Buffer[4]") - 1);
    assert_eq!(before.ownership, OwnershipState::Moved);
    let after = model.history.state_at(data, offset(&source, "return 0;"));
    assert_eq!(after.ownership, OwnershipState::Active);
    assert!(model.replacement_drops.is_empty(), "the old value was released by its new owner");
    assert!(model.history_disagreements().is_empty());
}

/// REQ-OWN-0073
#[test]
fn replacing_a_held_resource_is_a_drop_that_leaves_the_owner_active() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{\n    erg data = Buffer[2];\n    data = Buffer[4];\n    return 0;\n}}\n"
    );
    let model = analyzed(&source);
    let events = model.history.events(binding_index(&model, "data"));
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0].kind, events[0].cause.clone()),
        (OwnershipEventKind::Dropped, OwnershipCause::Replacement)
    );
    assert_eq!(events[0].ownership_after, OwnershipState::Active);
}

/// REQ-OWN-0073
#[test]
fn a_returned_owner_records_the_return() {
    let source = "verb make() -> Buffer {\n    erg data = Buffer[2];\n    return data;\n}\n";
    let model = analyzed(source);
    let events = model.history.events(binding_index(&model, "data"));
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0].kind, events[0].cause.clone()),
        (OwnershipEventKind::Moved, OwnershipCause::Return)
    );
}

/// REQ-OWN-0073, REQ-OWN-0077
#[test]
fn a_view_freezes_its_owner_and_releases_it_at_the_end_of_the_scope() {
    let source =
        "verb main() -> Int {\n    erg source = 1;\n    abs view = ref source;\n    return 0;\n}\n";
    let model = analyzed(source);
    let events = model.history.events(binding_index(&model, "source"));
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, OwnershipEventKind::Frozen);
    assert!(matches!(events[0].access_after, AccessState::Frozen { .. }));
    assert!(matches!(events[0].cause, OwnershipCause::View { .. }));
    assert_eq!(events[1].kind, OwnershipEventKind::Released);
    assert_eq!(events[1].access_after, AccessState::Mutable);
    let frozen = model.history.state_at(binding_index(&model, "source"), offset(source, "return"));
    assert!(matches!(frozen.access, AccessState::Frozen { .. }));
}

/// REQ-VIEW-0049, REQ-OWN-0073
#[test]
fn an_ins_loan_is_suspended_for_the_call_and_returned_after_it() {
    let source = "verb update(ins slot: Int) {\n    slot += 1;\n}\nverb main() -> Int {\n    erg value = 0;\n    update(slot: ins value);\n    return value;\n}\n";
    let model = analyzed(source);
    let value = binding_index(&model, "value");
    let events = model.history.events(value);
    assert_eq!(kinds(&model, "value"), [OwnershipEventKind::Loaned, OwnershipEventKind::Returned]);
    assert_eq!(
        events[0].cause,
        OwnershipCause::Loan {
            callee: "update".to_owned(),
            parameter: "slot".to_owned(),
            loan_id: 0
        }
    );
    assert_eq!(events[1].cause, OwnershipCause::LoanEnded { loan_id: 0 });
    let during = model.history.state_at(value, offset(source, "value);\n    return"));
    assert!(matches!(during.access, AccessState::Suspended { .. }));
    let after = model.history.state_at(value, offset(source, "return value"));
    assert_eq!(after.access, AccessState::Mutable);
}

/// REQ-OWN-0076
#[test]
fn a_correct_analysis_has_no_disagreement_and_a_tampered_model_has() {
    let source = format!("{PRELUDE}{BRANCHES}");
    let mut model = analyzed(&source);
    assert!(model.history_disagreements().is_empty());
    let data = binding_index(&model, "data");
    model.bindings[data].ownership = OwnershipState::Moved;
    let disagreements = model.history_disagreements();
    assert_eq!(disagreements.len(), 1);
    let message = disagreements[0].describe();
    assert!(message.contains("`data`"), "{message}");
    assert!(message.contains("Active") && message.contains("Moved"), "{message}");
}

#[test]
fn only_the_setters_write_the_state_of_a_binding() {
    fn visit(directory: &std::path::Path, violations: &mut Vec<String>) {
        for entry in std::fs::read_dir(directory).expect("read the directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                visit(&path, violations);
                continue;
            }
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            if !name.ends_with(".rs") || matches!(name, "recording.rs" | "state.rs" | "tests.rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("read the source");
            for (number, line) in source.lines().enumerate() {
                let writes = [
                    ".ownership = ",
                    ".access = ",
                    ".ownership =\n",
                    ".access =\n",
                    "&mut self.model.bindings",
                    "bindings.iter_mut",
                ];
                let line_end = format!("{line}\n");
                if writes.iter().any(|write| line_end.contains(write)) {
                    violations.push(format!("{}:{}: {}", path.display(), number + 1, line.trim()));
                }
            }
        }
    }
    let mut violations = Vec::new();
    visit(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/semantic"), &mut violations);
    assert!(violations.is_empty(), "state written outside the history setters: {violations:#?}");
}

const MOVING_LOOP: &str = "verb main() -> Int {\n    erg data = Buffer[2];\n    erg count = 0;\n    loop {\n        count += 1;\n        if count > 2 {\n            take(bytes: dat data);\n            break;\n        }\n    }\n    return 0;\n}\n";

/// REQ-OWN-0074
#[test]
fn a_loop_body_is_analyzed_once_and_joined_once_after_the_loop() {
    let source = format!("{PRELUDE}{MOVING_LOOP}");
    let model = analyzed(&source);
    assert_eq!(
        kinds(&model, "data"),
        [OwnershipEventKind::Moved, OwnershipEventKind::Restored, OwnershipEventKind::Joined],
        "one move for the one analysis of the body, one join after the loop"
    );
    let events = model.history.events(binding_index(&model, "data"));
    assert_eq!(events[1].cause, OwnershipCause::BranchStart(BranchConstruct::If));
    assert_eq!(events[2].cause, OwnershipCause::BranchJoin(BranchConstruct::Loop));
    assert_eq!(events[2].ownership_after, OwnershipState::Moved);
    assert_eq!(events[2].span.start, events[2].span.end, "a join is an empty span");
    assert!(events[2].span.start >= offset(&source, "break;\n        }\n    }"));
    assert!(events[2].span.start <= offset(&source, "return 0;"), "the join lies after the body");
}

/// REQ-OWN-0074
#[test]
fn a_loop_records_no_event_at_the_start_of_an_iteration() {
    let source = format!("{PRELUDE}{MOVING_LOOP}");
    let model = analyzed(&source);
    let data = binding_index(&model, "data");
    let body_start = offset(&source, "{\n        count += 1;");
    let events = model.history.events(data);
    assert!(
        events.iter().all(|event| event.span.start != body_start),
        "no event starts at the start of the body: {events:?}"
    );
    assert!(
        events
            .iter()
            .all(|event| event.cause != OwnershipCause::BranchStart(BranchConstruct::Loop)),
        "an iteration does not begin from a restored state: {events:?}"
    );
    let at_start = model.history.state_at(data, body_start);
    assert_eq!((at_start.ownership, at_start.event), (OwnershipState::Active, None));
    assert_eq!(kinds(&model, "count"), [], "a binding the loop does not move has no event");
}

/// REQ-OWN-0074
#[test]
fn a_dat_argument_in_a_loop_names_its_callee_and_parameter() {
    let source = format!("{PRELUDE}{MOVING_LOOP}");
    let model = analyzed(&source);
    let events = model.history.events(binding_index(&model, "data"));
    assert_eq!(events[0].kind, OwnershipEventKind::Moved);
    assert_eq!(
        events[0].cause,
        OwnershipCause::DatArgument { callee: "take".to_owned(), parameter: "bytes".to_owned() }
    );
}

/// REQ-OWN-0074
#[test]
fn an_ins_loan_in_a_loop_names_its_callee_and_parameter() {
    let source = "verb update(ins slot: Int) {\n    slot += 1;\n}\nverb main(abs flag: Bool) -> Int {\n    erg value = 0;\n    loop {\n        update(slot: ins value);\n        break;\n    }\n    return value;\n}\n";
    let model = analyzed(source);
    let events = model.history.events(binding_index(&model, "value"));
    assert_eq!(kinds(&model, "value"), [OwnershipEventKind::Loaned, OwnershipEventKind::Returned]);
    assert_eq!(
        events[0].cause,
        OwnershipCause::Loan {
            callee: "update".to_owned(),
            parameter: "slot".to_owned(),
            loan_id: 0
        }
    );
    assert_eq!(events[1].cause, OwnershipCause::LoanEnded { loan_id: 0 });
}

/// REQ-OWN-0074
#[test]
fn a_view_in_a_loop_names_its_borrow() {
    let source = "verb main(abs flag: Bool) -> Int {\n    erg source = 1;\n    loop {\n        abs view = ref source;\n        break;\n    }\n    return 0;\n}\n";
    let model = analyzed(source);
    let events = model.history.events(binding_index(&model, "source"));
    assert_eq!(kinds(&model, "source"), [OwnershipEventKind::Frozen, OwnershipEventKind::Released]);
    assert_eq!(events[0].cause, OwnershipCause::View { borrow_id: 0, holder: None });
    assert_eq!(events[1].cause, OwnershipCause::ViewEnded { borrow_id: 0 });
    assert_eq!(model.borrows[0].id, 0);
    assert_eq!(model.borrows[0].owner, "source");
}

/// REQ-OWN-0074
#[test]
fn a_view_stored_in_an_existing_binding_names_that_binding() {
    let source = "struct Hv { abs b: Buffer, }\nverb main(abs flag: Bool) -> Int {\n    erg first = Buffer[4];\n    erg second = Buffer[4];\n    erg held = Hv { b: first, };\n    loop {\n        held = Hv { b: second, };\n        break;\n    }\n    return 0;\n}\n";
    let model = analyzed(source);
    let held = binding_index(&model, "held");
    let freezes: Vec<_> = model
        .history
        .events(binding_index(&model, "second"))
        .iter()
        .filter(|event| event.kind == OwnershipEventKind::Frozen)
        .map(|event| event.cause.clone())
        .collect();
    assert!(
        freezes.contains(&OwnershipCause::View { borrow_id: 2, holder: Some(held) }),
        "the view stored in `held` names it as its holder: {freezes:?}"
    );
    assert!(
        freezes.contains(&OwnershipCause::View { borrow_id: 1, holder: None }),
        "the borrow of the construction names no holder: {freezes:?}"
    );
}
