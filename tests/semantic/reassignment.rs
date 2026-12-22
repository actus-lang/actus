//! ADR-0132: an assignment to a binding whose value was moved or dropped
//! stores the new value and makes the binding a live owner again. It releases
//! nothing, keeps every role, type and view check of an assignment to a live
//! binding, and leaves the join rule of branches (E1061) in force.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{OwnershipState, SemanticErrorKind, SemanticModel, analyze};

const PRELUDE: &str = "struct Holder { erg held: Buffer, } struct Holder2 { erg a: Buffer, erg b: Buffer, } \
verb take(dat b: Buffer) -> Int { return 1; } verb peek(abs b: Buffer) -> Int { return 1; } \
verb fill(ins b: Buffer) {} ";

fn analyze_main(body: &str) -> Result<SemanticModel, SemanticErrorKind> {
    let source = format!("{PRELUDE}verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map_err(|error| error.kind)
}

fn ownership_of(model: &SemanticModel, name: &str) -> OwnershipState {
    model.bindings.iter().rev().find(|binding| binding.name == name).unwrap().ownership.clone()
}

/// REQ-OWN-0049, REQ-CLEAN-0055
#[test]
fn an_assignment_after_a_move_makes_the_binding_active_without_a_release() {
    for body in [
        "erg b: Buffer = Buffer[1]; erg r = take(b: dat b); b = Buffer[2]; erg n = peek(b: abs b);",
        "erg b: Buffer = Buffer[1]; erg o = b; b = Buffer[2]; erg n = peek(b: abs b);",
        "erg b: Buffer = Buffer[1]; erg h = Holder { held: b, }; b = Buffer[2]; \
         erg n = peek(b: abs b);",
        "erg b: Buffer = Buffer[1]; erg r = take(b: dat b); b = Buffer[2]; b = Buffer[3];",
    ] {
        let model = analyze_main(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
        assert_eq!(ownership_of(&model, "b"), OwnershipState::Active, "{body}");
        // Only the second assignment of the last program replaces a live value.
        let released = usize::from(body.ends_with("b = Buffer[3];"));
        assert_eq!(model.replacement_drops.len(), released, "{body}");
        assert!(model.place_replacements.is_empty(), "{body}");
    }
}

/// REQ-OWN-0049, REQ-CLEAN-0055
#[test]
fn an_assignment_after_a_drop_makes_the_binding_active_without_a_release() {
    let model =
        analyze_main("erg b: Buffer = Buffer[1]; drop(b); b = Buffer[2]; erg n = peek(b: abs b);")
            .expect("accepted");
    assert_eq!(ownership_of(&model, "b"), OwnershipState::Active);
    assert!(model.replacement_drops.is_empty(), "{:?}", model.replacement_drops);
}

/// REQ-OWN-0049
#[test]
fn a_moved_struct_binding_can_be_assigned_again() {
    let model = analyze_main(
        "erg h: Holder = Holder { held: Buffer[1], }; drop(h); h = Holder { held: Buffer[2], };",
    )
    .expect("accepted");
    assert_eq!(ownership_of(&model, "h"), OwnershipState::Active);
}

/// REQ-OWN-0050
#[test]
fn a_loop_body_that_moves_and_assigns_again_is_accepted() {
    for body in [
        "erg b: Buffer = Buffer[1]; repeat erg i in 0 .. 3 { erg r = take(b: dat b); b = Buffer[2]; }",
        "erg b: Buffer = Buffer[1]; for erg i in 0..3 { drop(b); b = Buffer[2]; }",
        "erg b: Buffer = Buffer[1]; repeat erg i in 0 .. 3 { \
         if i == 1 { continue; } erg r = take(b: dat b); b = Buffer[2]; }",
    ] {
        let model = analyze_main(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
        assert_eq!(ownership_of(&model, "b"), OwnershipState::Active, "{body}");
    }
}

/// REQ-OWN-0050
#[test]
fn a_loop_body_that_moves_without_assigning_again_is_still_rejected() {
    let error = analyze_main(
        "erg b: Buffer = Buffer[1]; repeat erg i in 0 .. 3 { erg r = take(b: dat b); }",
    )
    .expect_err("the move repeats");
    assert!(matches!(error, SemanticErrorKind::MovedInPreviousIteration { .. }), "{error:?}");
}

/// REQ-OWN-0050, REQ-OWN-0111
#[test]
fn a_binding_moved_on_one_path_is_released_on_the_other_before_the_assignment() {
    let model = analyze_main(
        "erg b: Buffer = Buffer[1]; if true { erg r = take(b: dat b); } b = Buffer[2];",
    )
    .expect("the path that still holds `b` releases it");
    let released = model.implied_releases.iter().map(|release| release.arm).collect::<Vec<_>>();
    assert_eq!(released, [1], "the `else` that the `if` lacks");
    assert_eq!(ownership_of(&model, "b"), OwnershipState::Active);
    assert_eq!(model.reviving_assignments.len(), 1);
}

/// REQ-OWN-0050
#[test]
fn assigning_the_binding_on_the_path_that_moved_it_makes_the_join_agree() {
    for body in [
        "erg b: Buffer = Buffer[1]; if true { erg r = take(b: dat b); b = Buffer[3]; }",
        "erg b: Buffer = Buffer[1]; if true { drop(b); b = Buffer[3]; } else { drop(b); b = Buffer[4]; }",
    ] {
        let model = analyze_main(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
        assert_eq!(ownership_of(&model, "b"), OwnershipState::Active, "{body}");
    }
}

/// REQ-OWN-0049, REQ-OWN-0050
#[test]
fn an_assignment_after_a_dat_case_revives_the_subject() {
    let source = "enum Color { Red, } verb revived(erg color: Color) { \
        case dat color { Color.Red => 0, }; color = Color.Red; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let model = analyze(&parse(tokens).expect("source should parse"))
        .unwrap_or_else(|error| panic!("every arm consumed the subject: {:?}", error.kind));
    assert_eq!(ownership_of(&model, "color"), OwnershipState::Active);
    assert!(model.replacement_drops.is_empty(), "{:?}", model.replacement_drops);
}

/// REQ-OWN-0049
#[test]
fn a_read_or_a_compound_assignment_after_a_move_is_still_rejected() {
    for (body, dropped) in [
        ("erg b: Buffer = Buffer[1]; erg r = take(b: dat b); erg n = peek(b: abs b);", false),
        ("erg b: Buffer = Buffer[1]; erg r = take(b: dat b); b += 1;", false),
        ("erg b: Buffer = Buffer[1]; drop(b); erg n = peek(b: abs b);", true),
        ("erg b: Buffer = Buffer[1]; drop(b); b += 1;", true),
    ] {
        let error = analyze_main(body).expect_err(body);
        let expected = if dropped {
            matches!(error, SemanticErrorKind::UseAfterDrop { .. })
        } else {
            matches!(error, SemanticErrorKind::UseAfterMove { .. })
        };
        assert!(expected, "{body}: {error:?}");
    }
}

/// REQ-OWN-0049
#[test]
fn every_other_write_to_a_moved_binding_is_still_rejected() {
    for body in [
        "erg b: Buffer = Buffer[1]; drop(b); append(ins b, 1u8);",
        "erg b: Buffer = Buffer[1]; erg r = take(b: dat b); fill(b: ins b);",
        "erg h: Holder = Holder { held: Buffer[1], }; drop(h); h.held = Buffer[2];",
    ] {
        let error = analyze_main(body).expect_err(body);
        assert!(
            matches!(
                error,
                SemanticErrorKind::UseAfterMove { .. } | SemanticErrorKind::UseAfterDrop { .. }
            ),
            "{body}: {error:?}"
        );
    }
}

/// REQ-OWN-0049
#[test]
fn a_second_drop_is_still_rejected() {
    let error = analyze_main("erg b: Buffer = Buffer[1]; drop(b); drop(b);").expect_err("twice");
    assert!(matches!(error, SemanticErrorKind::DoubleDrop { .. }), "{error:?}");
}

/// REQ-OWN-0049
#[test]
fn an_assignment_to_a_moved_binding_keeps_the_type_check() {
    let error = analyze_main("erg b: Buffer = Buffer[1]; drop(b); b = 3;")
        .expect_err("a Buffer binding cannot hold an Int");
    assert!(matches!(error, SemanticErrorKind::BindingTypeMismatch { .. }), "{error:?}");
}

/// REQ-OWN-0049
#[test]
fn an_abs_or_constant_binding_is_still_not_assignable() {
    for (source, abs) in [
        ("verb f(abs p: Buffer) { p = Buffer[2]; }", true),
        ("const LIMIT: Int = 1; verb main() { LIMIT = 2; }", false),
    ] {
        let (tokens, _) = scan(source);
        let error = analyze(&parse(tokens).expect("parses")).expect_err(source).kind;
        let rejected = if abs {
            matches!(error, SemanticErrorKind::InvalidMutation { .. })
        } else {
            matches!(error, SemanticErrorKind::AssignToConstant { .. })
        };
        assert!(rejected, "{source}: {error:?}");
    }
}

/// REQ-VIEW-0047
#[test]
fn a_frozen_binding_is_still_rejected() {
    let error = analyze_main(
        "erg b: Buffer = Buffer[1]; abs v = ref b; b = Buffer[2]; erg n = peek(b: abs v);",
    )
    .expect_err("frozen");
    assert!(matches!(error, SemanticErrorKind::MutateFrozen { .. }), "{error:?}");
}

/// A whole assignment to a partially moved binding gives it a new value and makes it whole
/// again (ADR-0132, 2026-12-09); before bug #251 it was rejected as a use of a moved binding.
///
/// REQ-OWN-0049, REQ-CLEAN-0085, BUG-0251
#[test]
fn a_whole_assignment_to_a_partially_moved_binding_makes_it_whole() {
    analyze_main(
        "erg h: Holder2 = Holder2 { a: Buffer[1], b: Buffer[1], }; erg r = take(b: dat h.a); \
         h = Holder2 { a: Buffer[2], b: Buffer[2], };",
    )
    .expect("partially moved");
}

/// The model names each assignment that gives a value to an owner whose value was moved or
/// dropped, and no assignment to an owner that holds its value: code generation builds the
/// value of the first kind in storage of its own (ADR-0046).
/// REQ-CG-0024, REQ-OWN-0049, BUG-0235
#[test]
fn the_model_names_each_assignment_that_revives_an_owner() {
    for (body, revivals) in [
        ("erg h = Holder { held: Buffer[1], }; erg o = h; h = Holder { held: Buffer[2], };", 1),
        ("erg h = Holder { held: Buffer[1], }; drop(h); h = Holder { held: Buffer[2], };", 1),
        ("erg h = Holder { held: Buffer[1], }; h = Holder { held: Buffer[2], };", 0),
        (
            "erg h = Holder { held: Buffer[1], }; erg o = h; h = Holder { held: Buffer[2], }; \
             h = Holder { held: Buffer[3], };",
            1,
        ),
        ("erg b: Buffer = Buffer[1]; erg r = take(b: dat b); b = Buffer[2];", 1),
    ] {
        let model = analyze_main(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
        assert_eq!(model.reviving_assignments.len(), revivals, "{body}");
    }
}
