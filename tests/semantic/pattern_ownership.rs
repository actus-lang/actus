use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{CleanupAction, OwnershipState, SemanticErrorKind, SemanticModel, analyze};

fn analyze_source(source: &str) -> Result<SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

/// REQ-OWN-0008
#[test]
fn nested_dat_cases_keep_payload_cleanup_branch_local() {
    let model = analyze_source(
        "enum Inner { Data(Buffer), Empty, } enum Outer { Wrapped(Inner), Empty, } verb consume(erg outer: Outer) { case dat outer { Outer.Wrapped(inner) => { case dat inner { Inner.Data(payload) => { drop(payload); }, Inner.Empty => 0, }; }, Outer.Empty => 0, }; }",
    )
    .expect("nested dat cases should preserve ownership and cleanup");

    let outer = model.bindings.iter().find(|binding| binding.name == "outer").unwrap();
    assert_eq!(outer.ownership, OwnershipState::Moved);
    assert!(model.cleanup_plans.iter().all(|plan| {
        plan.actions
            .iter()
            .filter(|action| matches!(action, CleanupAction::DropBinding { .. }))
            .count()
            <= 1
    }));
}

/// REQ-VIEW-0007
#[test]
fn nested_abs_cases_restore_the_outer_owner_after_branch_join() {
    let model = analyze_source(
        "enum Inner { Ready, } enum Outer { Wrapped(Inner), Empty, } verb inspect(erg outer: Outer) { case abs outer { Outer.Wrapped(inner) => { case abs inner { Inner.Ready => 1, }; }, Outer.Empty => 0, }; outer = Outer.Empty; }",
    )
    .expect("nested abs cases should restore the owner after all branches");

    let outer = model.bindings.iter().find(|binding| binding.name == "outer").unwrap();
    assert_eq!(outer.ownership, OwnershipState::Active);
}

/// REQ-CLEAN-0001
#[test]
fn dat_case_return_unwinds_remaining_payload_once() {
    let model = analyze_source(
        "enum Message { Data(Buffer), Empty, } verb consume(erg message: Message) -> Int { case dat message { Message.Data(payload) => { return 1; }, Message.Empty => { return 0; }, }; }",
    )
    .expect("case return should produce a valid cleanup plan");

    let payload_index =
        model.bindings.iter().position(|binding| binding.name == "payload").unwrap();
    let drops = model
        .return_unwind_plans
        .iter()
        .flat_map(|plan| plan.scopes.iter())
        .flat_map(|scope| scope.actions.iter())
        .filter(|action| matches!(action, CleanupAction::DropBinding { binding_index } if *binding_index == payload_index))
        .count();
    assert_eq!(drops, 1);
}

#[test]
fn ignores_terminal_dat_move_branches_when_joining_case_state() {
    analyze_source(
        "enum Failure { Failed, } verb consume(dat payload: Buffer) -> Int { return 0; } verb inspect(erg payload: Buffer, erg result: Result[Int, Failure]) -> Int { return case dat result { Result.Ok(_) => { consume(payload: dat payload); return 0; }, Result.Err(_) => { return 1; }, }; }",
    )
    .expect("terminal branches must not require an ownership join");
}

#[test]
fn still_rejects_use_after_dat_move_before_case_return() {
    let error = analyze_source(
        "enum Failure { Failed, } verb consume(dat payload: Buffer) -> Int { return 0; } verb inspect(erg payload: Buffer, erg result: Result[Int, Failure]) -> Int { return case dat result { Result.Ok(_) => { consume(payload: dat payload); append(ins payload, 1u8); return 0; }, Result.Err(_) => { return 1; }, }; }",
    )
    .expect_err("a moved binding must remain unavailable before return");
    assert!(matches!(error.kind, SemanticErrorKind::UseAfterMove { name } if name == "payload"));
}

/// REQ-OWN-0007
#[test]
fn isolates_ownership_transfers_between_abs_case_branches() {
    analyze_source(
        "enum Color { Red, Green, } verb inspect(erg color: Color, erg payload: Buffer) { case abs color { Color.Red => { erg first = payload; }, Color.Green => { erg second = payload; }, }; }",
    )
    .expect("each alternative branch should start with the same payload owner");
}

/// REQ-OWN-0007
#[test]
fn joins_drops_from_each_abs_case_branch() {
    let model = analyze_source(
        "enum Color { Red, Green, } verb inspect(erg color: Color, erg payload: Buffer) { case abs color { Color.Red => { drop(payload); }, Color.Green => { drop(payload); }, }; }",
    )
    .expect("each alternative branch should observe an active payload owner");
    let payload = model
        .bindings
        .iter()
        .find(|binding| binding.name == "payload")
        .expect("payload binding should exist");
    assert_eq!(payload.ownership, OwnershipState::Dropped);
}

/// REQ-OWN-0010
#[test]
fn joins_identical_ownership_transitions_after_abs_case() {
    let model = analyze_source(
        "enum Color { Red, Green, } verb inspect(erg color: Color, erg payload: Buffer) { case abs color { Color.Red => { erg first = payload; }, Color.Green => { erg second = payload; }, }; }",
    )
    .expect("branches with identical ownership states should join");

    let payload = model
        .bindings
        .iter()
        .find(|binding| binding.name == "payload")
        .expect("payload binding should exist");
    assert_eq!(payload.ownership, OwnershipState::Moved);
}

/// REQ-OWN-0010, REQ-OWN-0111
#[test]
fn releases_an_owner_in_the_arm_that_does_not_hand_it_over() {
    let model = analyze_source(
        "enum Color { Red, Green, } verb inspect(erg color: Color, erg payload: Buffer) { case abs color { Color.Red => { erg first = payload; }, Color.Green => 0, }; }",
    )
    .expect("the arm that still holds the owner releases it");

    let released = model
        .implied_releases
        .iter()
        .map(|release| (release.arm, release.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(released, [(1, "payload")]);
    let payload = model
        .bindings
        .iter()
        .find(|binding| binding.name == "payload")
        .expect("payload binding should exist");
    assert_eq!(payload.ownership, OwnershipState::Moved);
}

/// REQ-OWN-0010, REQ-OWN-0013, REQ-OWN-0115
#[test]
fn rejects_incompatible_ownership_states_at_case_join() {
    let error = analyze_source(
        "struct Pack { erg b: Buffer, n: Int, } enum Color { Red, Green, } verb inspect(erg color: Color, erg payload: Pack) { case abs color { Color.Red => { erg first = payload.b; }, Color.Green => 0, }; }",
    )
    .expect_err("branches with different ownership states should be rejected");

    assert!(matches!(
        error.kind,
        SemanticErrorKind::BranchStateMismatch { name, .. } if name == "payload"
    ));
}

/// REQ-VIEW-0008
#[test]
fn accepts_bool_pattern_guards_with_read_only_bindings() {
    analyze_source(
        "enum Color { Red, Green, } verb inspect(abs ready: Bool, erg color: Color) { case abs color { Color.Red if ready => 1, _ => 0, }; }",
    )
    .expect("bool guards over read-only bindings should be valid");
}

/// REQ-TYPE-0001
#[test]
fn rejects_non_bool_pattern_guards() {
    let error = analyze_source(
        "enum Color { Red, Green, } verb inspect(erg count: Int, erg color: Color) { case abs color { Color.Red if count => 1, _ => 0, }; }",
    )
    .expect_err("pattern guards must return Bool");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::GuardTypeMismatch { found } if found == "Int"
    ));
}

/// REQ-OWN-0011
#[test]
fn rejects_move_calls_inside_pattern_guards() {
    let error = analyze_source(
        "enum Color { Red, Green, } verb consume(dat payload: Buffer) { drop(payload); } verb inspect(erg color: Color, erg payload: Buffer) { case abs color { Color.Red if consume(payload: payload) => 1, _ => 0, }; }",
    )
    .expect_err("guards must not move resources through calls");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidGuardAccess { name } if name == "consume"
    ));
}

/// REQ-OWN-0012
#[test]
fn a_failed_guard_leaves_the_subject_and_what_it_read_to_the_next_pattern() {
    let model = analyze_source(
        "enum Holder { Full(Buffer), Empty, } \
         verb big(abs b: Buffer) -> Bool { return buffer_length(buffer: abs b) > 2; } \
         verb consume(dat held: Buffer) { drop(held); } \
         verb pick(dat h: Holder, erg extra: Buffer) { case dat h { \
         Holder.Full(b) if big(b: abs b) => { drop(b); drop(extra); }, \
         Holder.Full(b) if big(b: abs extra) => { consume(held: dat b); drop(extra); }, \
         Holder.Full(b) => { consume(held: dat b); drop(extra); }, \
         Holder.Empty => { drop(extra); }, }; }",
    )
    .expect("the pattern after a failed guard receives the payload and the owner the guard read");
    for (name, state) in [("h", OwnershipState::Moved), ("extra", OwnershipState::Dropped)] {
        let binding = model.bindings.iter().find(|binding| binding.name == name).unwrap();
        assert_eq!(binding.ownership, state, "{name}");
        assert_eq!(binding.access, actus::semantic::AccessState::Mutable, "{name}");
    }
}
