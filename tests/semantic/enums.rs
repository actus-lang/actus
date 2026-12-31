use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

#[test]
fn registers_enums_and_validates_unit_and_payload_construction() {
    analyze_source(
        "enum Color { Red, Green, } enum Message { Move(Int, Int), Write { text: String, }, Flag(Bool), } verb main(erg flag: Bool) { erg color: Color = Color.Red; erg move: Message = Message.Move(1, 2); erg write: Message = Message.Write(text: \"ok\"); erg flag_message: Message = Message.Flag(flag); }",
    )
    .expect("valid enum declarations and constructions should pass");
}

#[test]
fn accepts_equality_for_values_of_the_same_unit_enum() {
    analyze_source(
        "enum State { Ready, Busy, } verb same(erg left: State, erg right: State) -> Bool { return left == right; }",
    )
    .expect("unit enum equality should be accepted");
}

#[test]
fn rejects_equality_for_enum_values_with_payloads() {
    let error = analyze_source(
        "enum State { Ready(Int), Busy, } verb same(erg left: State, erg right: State) -> Bool { return left == right; }",
    )
    .expect_err("payload enum equality must remain unsupported");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch { callee, .. } if callee == "equality operator"
    ));
}

#[test]
fn rejects_invalid_enum_variants_and_payload_arguments() {
    let unknown_variant =
        analyze_source("enum Color { Red, } verb main() { erg color: Color = Color.Blue; }")
            .expect_err("unknown enum variants must fail");
    assert!(matches!(
        unknown_variant.kind,
        SemanticErrorKind::UnknownEnumVariant { enum_name, variant }
            if enum_name == "Color" && variant == "Blue"
    ));

    let wrong_count = analyze_source(
        "enum Message { Move(Int, Int), } verb main() { erg message: Message = Message.Move(1); }",
    )
    .expect_err("wrong payload arity must fail");
    assert!(matches!(
        wrong_count.kind,
        SemanticErrorKind::EnumVariantArgumentCount { expected: 2, found: 1, .. }
    ));

    let wrong_type = analyze_source(
        "enum Message { Move(Int), } verb main() { erg message: Message = Message.Move(\"wrong\"); }",
    )
    .expect_err("wrong payload types must fail");
    assert!(matches!(
        wrong_type.kind,
        SemanticErrorKind::EnumVariantArgumentTypeMismatch { expected, found, .. }
            if expected == "Int" && found == "String"
    ));

    let wrong_name = analyze_source(
        "enum Message { Write { text: String, }, } verb main() { erg message: Message = Message.Write(body: \"wrong\"); }",
    )
    .expect_err("unknown named payload fields must fail");
    assert!(matches!(
        wrong_name.kind,
        SemanticErrorKind::EnumVariantArgumentName { name, .. } if name == "body"
    ));
}

/// REQ-OWN-0028, REQ-TYPE-0003
#[test]
fn rejects_unknown_and_recursive_enum_payload_types() {
    let unknown_type = analyze_source("enum Message { Invalid(Missing), }")
        .expect_err("unknown enum payload types must fail");
    assert!(matches!(
        unknown_type.kind,
        SemanticErrorKind::UnknownType { name } if name == "Missing"
    ));

    let recursive = analyze_source("enum Node { Next(Node), }")
        .expect_err("direct recursive enum payloads must fail");
    assert!(matches!(
        recursive.kind,
        SemanticErrorKind::RecursiveType { name } if name == "Node"
    ));
}

#[test]
fn rejects_empty_enums_before_codegen() {
    let error = analyze_source("enum Nothing { } verb main() -> Int { return 0; }")
        .expect_err("empty enums must not enter code generation");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::EmptyEnum { name } if name == "Nothing"
    ));
}

#[test]
fn validates_exhaustive_enum_patterns_and_payload_bindings() {
    analyze_source(
        "enum Color { Red, Green, } enum Message { Move(Int, Int), Write { text: String, }, } verb choose(erg color: Color) -> Int { return case color { Color.Red => 1, Color.Green => 2, }; } verb read(erg message: Message) -> Int { return case message { Message.Move(x, y) => x + y, Message.Write(text: text) => { println(string: abs text); 0; }, }; }",
    )
    .expect("complete enum patterns and typed bindings should pass");
}

#[test]
fn applies_generic_enum_ownership_to_payload_cleanup() {
    let model = analyze_source(
        "enum Box[T] { Some(T), None, } verb main(erg item: Box[Buffer]) -> Int { return case dat item { Box.Some(_) => 42, Box.None => 0, }; }",
    )
    .expect("generic enum ownership should be valid");
    assert!(model.cleanup_plans.iter().any(|plan| {
        plan.actions
            .iter()
            .any(|action| matches!(action, actus::semantic::CleanupAction::DropPayloadField { .. }))
    }));
}

#[test]
fn rejects_use_after_move_for_generic_enum_owners() {
    let error = analyze_source(
        "enum Box[T] { Some(T), None, } verb consume(dat item: Box[Int]) { } verb main(erg item: Box[Int]) -> Box[Int] { consume(item: dat item); return item; }",
    )
    .expect_err("moved generic enum owners must not be reused");
    assert!(matches!(error.kind, SemanticErrorKind::UseAfterMove { name } if name == "item"));
}

#[test]
fn rejects_non_exhaustive_enum_and_primitive_patterns() {
    let enum_error = analyze_source(
        "enum Color { Red, Green, } verb choose(erg color: Color) -> Int { return case color { Color.Red => 1, }; }",
    )
    .expect_err("enum matches must cover every variant");
    assert!(matches!(
        enum_error.kind,
        SemanticErrorKind::NonExhaustiveMatch { subject, missing }
            if subject == "Color" && missing == vec!["Green"]
    ));

    let primitive_error =
        analyze_source("verb choose(erg value: Int) -> Int { return case value { 1 => 1, }; }")
            .expect_err("primitive matches require a wildcard");
    assert!(matches!(
        primitive_error.kind,
        SemanticErrorKind::NonExhaustiveMatch { subject, .. } if subject == "Int"
    ));
}

#[test]
fn guarded_patterns_do_not_provide_exhaustiveness() {
    let primitive_error = analyze_source(
        "verb choose(erg ready: Bool, erg value: Int) -> Int { return case value { _ if ready => 1, }; }",
    )
    .expect_err("a guarded primitive wildcard must not cover every value");
    assert!(matches!(
        primitive_error.kind,
        SemanticErrorKind::NonExhaustiveMatch { subject, .. } if subject == "Int"
    ));

    let enum_error = analyze_source(
        "enum Color { Red, Green, } verb choose(erg ready: Bool, erg color: Color) -> Int { return case color { Color.Red if ready => 1, Color.Green => 2, }; }",
    )
    .expect_err("a guarded enum variant must remain uncovered");
    assert!(matches!(
        enum_error.kind,
        SemanticErrorKind::NonExhaustiveMatch { subject, missing }
            if subject == "Color" && missing == vec!["Red"]
    ));
}

#[test]
fn guarded_patterns_can_fall_through_to_an_unguarded_wildcard() {
    analyze_source(
        "verb choose(erg ready: Bool, erg value: Int) -> Int { return case value { _ if ready => 1, _ => 2, }; }",
    )
    .expect("an unguarded wildcard must close the guarded case");
}

#[test]
fn accepts_plain_scalar_case_without_ownership_annotation() {
    let model = analyze_source(
        "verb choose(erg status: Int) -> Int { return case status { 0 => 1, _ => 2, }; }",
    )
    .expect("plain scalar case should not create a borrow requirement");
    assert!(model.borrows.is_empty());
}

#[test]
fn accepts_case_subjects_on_aggregate_fields() {
    analyze_source(
        "enum State { Ready, Busy, } struct Slot { state: State, } verb inspect(erg slot: Slot) -> Int { return case slot.state { State.Ready => 1, State.Busy => 2, }; }",
    )
    .expect("case subjects may be enum fields of an aggregate");

    analyze_source(
        "enum State { Ready, Busy, } struct Slot { state: State, } verb inspect(erg slot: Slot) -> Int { return case abs slot.state { State.Ready => 1, State.Busy => 2, }; }",
    )
    .expect("abs case subjects may be enum fields of an aggregate");
}

#[test]
fn rejects_duplicate_and_unreachable_patterns() {
    let duplicate = analyze_source(
        "enum Color { Red, Green, } verb choose(erg color: Color) -> Int { return case color { Color.Red => 1, Color.Red => 2, _ => 0, }; }",
    )
    .expect_err("duplicate variants must fail");
    assert!(matches!(
        duplicate.kind,
        SemanticErrorKind::DuplicatePattern { pattern } if pattern == "Color.Red"
    ));

    let unreachable = analyze_source(
        "enum Color { Red, } verb choose(erg color: Color) -> Int { return case color { _ => 0, Color.Red => 1, }; }",
    )
    .expect_err("patterns after a wildcard must fail");
    assert!(matches!(
        unreachable.kind,
        SemanticErrorKind::UnreachablePattern { pattern } if pattern == "Color.Red"
    ));
}

/// REQ-VIEW-0005, REQ-VIEW-0006, REQ-VIEW-0007
#[test]
fn keeps_abs_case_subjects_read_only_and_restores_the_owner() {
    let mutation = analyze_source(
        "enum Message { Move(Int), } verb broken(erg message: Message) { case abs message { Message.Move(x) => { x = 2; }, }; }",
    )
    .expect_err("abs case payloads must not be mutable");
    assert!(matches!(
        mutation.kind,
        SemanticErrorKind::InvalidMutation { name } if name == "x"
    ));

    let model = analyze_source(
        "enum Color { Red, } verb valid(erg color: Color) { case abs color { Color.Red => 0, }; color = Color.Red; }",
    )
    .expect("the owner should become active after an abs case");
    assert_eq!(model.bindings[0].ownership, actus::semantic::OwnershipState::Active);
}

/// REQ-OWN-0008
#[test]
fn consumes_dat_case_subjects_and_rejects_abs_subjects() {
    let moved = analyze_source(
        "enum Color { Red, } verb broken(erg color: Color) { case dat color { Color.Red => 0, }; case abs color { Color.Red => 0, }; }",
    )
    .expect_err("dat case subjects must be moved after matching");
    assert!(matches!(
        moved.kind,
        SemanticErrorKind::UseAfterMove { name } if name == "color"
    ));

    let invalid = analyze_source(
        "enum Color { Red, } verb broken(abs color: Color) { case dat color { Color.Red => 0, }; }",
    )
    .expect_err("dat matching must require ownership");
    assert!(matches!(
        invalid.kind,
        SemanticErrorKind::InvalidCaseRole { mode, subject }
            if mode == "dat" && subject == "color"
    ));
}

#[test]
fn gives_dat_payload_bindings_owned_cleanup() {
    let model = analyze_source(
        "enum Message { Move(Int, Int), } verb consume(erg message: Message) { case dat message { Message.Move(x, y) => { drop(x); drop(y); }, }; }",
    )
    .expect("dat payload bindings should be owned in the branch");
    assert_eq!(model.bindings[1].role, actus::ast::Role::Dat);
    assert_eq!(model.bindings[2].role, actus::ast::Role::Dat);
    assert!(model.cleanup_plans.iter().all(|plan| {
        plan.actions.iter().all(|action| {
            !matches!(action, actus::semantic::CleanupAction::DropBinding { binding_index: 1 | 2 })
        })
    }));
}

/// REQ-OWN-0008, REQ-CLEAN-0001
#[test]
fn tracks_partial_dat_payload_moves_without_double_drops() {
    let model = analyze_source(
        "enum Message { Move { payload: Buffer, keep: Buffer, }, } verb inspect(erg message: Message) { case dat message { Message.Move(payload: moved, keep: _) => { drop(moved); }, }; }",
    )
    .expect("partial dat payload moves should produce cleanup plans");
    let subject_index =
        model.bindings.iter().position(|binding| binding.name == "message").unwrap();
    let moved_index = model.bindings.iter().position(|binding| binding.name == "moved").unwrap();
    let payload_drops = model
        .cleanup_plans
        .iter()
        .flat_map(|plan| plan.actions.iter())
        .filter(|action| {
            matches!(
                action,
                actus::semantic::CleanupAction::DropPayloadField {
                    binding_index,
                    enum_name,
                    variant,
                    field,
                } if *binding_index == subject_index
                    && enum_name == "Message"
                    && variant == "Move"
                    && field == "keep"
            )
        })
        .count();
    assert_eq!(payload_drops, 1);
    assert!(!model.cleanup_plans.iter().any(|plan| {
        plan.actions.iter().any(|action| {
            matches!(
                action,
                actus::semantic::CleanupAction::DropBinding { binding_index }
                    if *binding_index == moved_index
            )
        })
    }));
}

#[test]
fn accepts_a_struct_payload_declared_after_the_enum() {
    analyze_source(
        "enum Mine { A(Inner), B, } struct Inner { x: Int, } verb main() -> Int { erg m: Mine = Mine.A(Inner { x: 1, }); return 0; }",
    )
    .expect("an enum payload may name a struct declared later");
}

#[test]
fn accepts_a_struct_payload_declared_before_the_enum() {
    analyze_source(
        "struct Inner { x: Int, } enum Mine { A(Inner), B, } verb main() -> Int { erg m: Mine = Mine.A(Inner { x: 1, }); return 0; }",
    )
    .expect("an enum payload may name a struct declared earlier");
}

#[test]
fn accepts_a_pack_payload_in_either_order() {
    let pack =
        "pack Frame { erg storage: Array[u8, 1]; layout little; fields { erg marker: u8 at 0; } }";
    for source in [
        format!("enum Mine {{ A(Frame), B, }} {pack} verb main() -> Int {{ return 0; }}"),
        format!("{pack} enum Mine {{ A(Frame), B, }} verb main() -> Int {{ return 0; }}"),
    ] {
        analyze_source(&source).expect("an enum payload may name a pack");
    }
}

#[test]
fn accepts_a_nested_enum_payload_in_either_order() {
    for source in [
        "enum Outer { A(Inner), B, } enum Inner { X, Y, } verb main() -> Int { return 0; }",
        "enum Inner { X, Y, } enum Outer { A(Inner), B, } verb main() -> Int { return 0; }",
    ] {
        analyze_source(source).expect("an enum payload may name another enum");
    }
}

#[test]
fn rejects_an_enum_payload_with_an_unknown_type_name() {
    let error = analyze_source("enum Mine { A(Missing), B, } verb main() -> Int { return 0; }")
        .expect_err("an unknown payload type must fail");
    assert!(matches!(error.kind, SemanticErrorKind::UnknownType { name } if name == "Missing"));
}
