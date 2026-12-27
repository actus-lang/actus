use actus::ast::Role;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    CleanupAction, ConstantError, LoopExitKind, OwnershipState, SemanticErrorKind, analyze,
};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let source = format!(
        "unsafe extern \"C\" verb make() -> Buffer; unsafe extern \"C\" verb inspect(abs view: Buffer); {source}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

#[test]
fn tracks_parameters_and_nested_borrow_records() {
    let model = analyze_source(
        "verb inspect_buffer(erg buffer: Buffer) { { abs view = ref buffer; { abs nested = ref buffer; inspect(abs nested); } inspect(abs view); } }",
    )
    .expect("source should pass semantic analysis");

    assert_eq!(model.bindings[0].role, Role::Erg);
    assert_eq!(model.borrows.len(), 2);
    assert_eq!(model.borrows[0].owner, "buffer");
    assert_eq!(model.bindings[0].ownership, OwnershipState::Active);
}

#[test]
fn rejects_undeclared_identifiers() {
    let error = analyze_source("verb broken() { inspect(missing); }")
        .expect_err("missing binding must fail");
    assert!(
        matches!(error.kind, SemanticErrorKind::UndeclaredIdentifier { name } if name == "missing")
    );
}

#[test]
fn rejects_null_as_a_source_level_value() {
    let error = analyze_source("verb broken() { erg value = null; }")
        .expect_err("null must not be a source-level Actus value");
    assert!(
        matches!(error.kind, SemanticErrorKind::UndeclaredIdentifier { name } if name == "null")
    );
}

#[test]
fn validates_compound_assignments_as_typed_place_operations() {
    analyze_source("verb update(erg index: u32) { index += 1u32; index <<= 1u32; }")
        .expect("matching integer compound assignments should pass");
    let error = analyze_source("verb broken(erg ready: Bool) { ready += 1; }")
        .expect_err("compound assignments must reject non-numeric operands");
    assert!(matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }));
}

#[test]
fn rejects_duplicate_bindings_and_shadowing() {
    let duplicate = analyze_source("verb broken() { erg value = 1; erg value = 2; }")
        .expect_err("duplicate binding must fail");
    assert!(
        matches!(duplicate.kind, SemanticErrorKind::DuplicateBinding { name } if name == "value")
    );

    let shadow = analyze_source("verb broken(erg value: Buffer) { { erg value = 1; } }")
        .expect_err("shadowing must fail");
    assert!(matches!(shadow.kind, SemanticErrorKind::ShadowedBinding { name } if name == "value"));
}

/// REQ-MOD-0030
#[test]
fn a_binding_does_not_take_the_name_of_a_constant() {
    for program in [
        "const N: Int = 5; verb f(erg N: Int) -> Int { return N; }",
        "const N: Int = 5; verb f() -> Int { erg N = 7; return N; }",
        "const N: Int = 5; verb f() { for erg N in 0..3 { } }",
        "const N: Int = 5; verb f(abs o: Option[Int]) -> Int { return case abs o { Option.Some(N) => N, _ => 0, }; }",
        "verb f[N: Usize](abs a: Array[Int, N], erg N: Int) -> Int { return N; }",
        "verb f[N: Usize](abs a: Array[Int, N]) -> Int { erg N = 77; return N; }",
    ] {
        let error = analyze_source(program).expect_err(program);
        assert!(
            matches!(
                &error.kind,
                SemanticErrorKind::Constant(ConstantError::NameTaken { name }) if name == "N"
            ),
            "{program}: {error:?}"
        );
    }
    for program in [
        "verb f[N: Usize](abs a: Array[Int, N]) -> Int { return N as Int; } verb g(erg N: Int) -> Int { return N; }",
        "const N: Int = 5; struct P { N: Int, } verb f(abs p: P) -> Int { return p.N + N; }",
    ] {
        analyze_source(program).expect(program);
    }
}

#[test]
fn rejects_borrowing_non_owner_bindings() {
    let error = analyze_source("verb broken(abs view: Buffer) { abs nested = ref view; }")
        .expect_err("borrowing an abs binding must fail");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidBorrowTarget { name } if name == "view")
    );
}

/// REQ-OWN-0052, REQ-OWN-0071
#[test]
fn moves_dat_arguments_and_rejects_use_after_move() {
    let error = analyze_source(
        "verb consume(dat packet: Buffer) { drop(packet); } verb caller() { erg buffer = make(); consume(packet: dat buffer); inspect(buffer); }",
    )
    .expect_err("a moved binding must not be reusable");
    assert!(matches!(error.kind, SemanticErrorKind::UseAfterMove { name } if name == "buffer"));
}

#[test]
fn rejects_move_of_a_frozen_owner() {
    let error = analyze_source(
        "verb consume(dat packet: Buffer) { drop(packet); } verb caller() { erg buffer = make(); { abs view = ref buffer; consume(packet: buffer); } }",
    )
    .expect_err("a frozen binding must not be moved");
    assert!(
        matches!(error.kind, SemanticErrorKind::MoveFrozen { name, borrow_ids } if name == "buffer" && borrow_ids == vec![0])
    );
}

#[test]
fn tracks_explicit_drop_and_rejects_double_drop_and_borrow_drop() {
    let double_drop =
        analyze_source("verb broken() { erg value = make(); drop(value); drop(value); }")
            .expect_err("double drop must fail");
    assert!(matches!(double_drop.kind, SemanticErrorKind::DoubleDrop { name } if name == "value"));

    let borrow_drop = analyze_source(
        "verb broken() { erg value = make(); { abs view = ref value; drop(view); } }",
    )
    .expect_err("dropping a borrow must fail");
    assert!(matches!(borrow_drop.kind, SemanticErrorKind::DropBorrow { name } if name == "view"));
}

#[test]
fn validates_named_and_positional_call_arguments() {
    let unknown = analyze_source(
        "verb consume(dat packet: Buffer) { drop(packet); } verb caller() { erg value = make(); consume(other: value); }",
    )
    .expect_err("unknown parameter names must fail");
    assert!(
        matches!(unknown.kind, SemanticErrorKind::UnknownParameter { name, .. } if name == "other")
    );

    let mixed = analyze_source(
        "verb consume(dat packet: Buffer, erg target: Buffer) { drop(packet); } verb caller() { erg value = make(); consume(value, target: value); }",
    )
    .expect_err("mixed argument modes must fail");
    assert!(
        matches!(mixed.kind, SemanticErrorKind::MixedArgumentModes { callee } if callee == "consume")
    );
}

#[test]
fn validates_nested_call_roles_and_try_propagation() {
    analyze_source(
        "enum IoError { Failed, } verb update(ins slot: Int) { slot += 1; } verb observe(abs slot: Int) { } verb consume(dat slot: Int) { } verb produce() -> Result[Int, IoError] { return Ok(42); } verb worker() -> Result[Int, IoError] { erg value = 0; if true { update(slot: ins value); } else { observe(slot: abs value); } { erg owned = 0; consume(slot: dat owned); } loop { case true { true => { break; }, _ => { continue; }, }; } return produce()?; }",
    )
    .expect("nested calls must preserve ownership roles and try propagation");
}

#[test]
fn validates_case_branch_result_types_and_divergence() {
    analyze_source(
        "verb choose(erg ready: Bool) -> Int { return case ready { true => { return 41; }, _ => 42, }; }",
    )
    .expect("a diverging case branch may coexist with the typed branch");

    let error = analyze_source(
        "verb choose(erg ready: Bool) { erg selected = case ready { true => 41, _ => 42u8, }; }",
    )
    .expect_err("case branches with incompatible inferred types must fail");
    assert!(
        matches!(error.kind, SemanticErrorKind::TypeMismatch { callee, .. } if callee == "case")
    );
}

#[test]
fn else_if_statement_branches_ending_in_calls_have_no_value() {
    analyze_source(
        "verb report(abs code: Int) -> Int { return 0; } verb classify(erg value: Int) { if value > 10 { report(code: abs value); } else if value > 5 { report(code: abs value); } else { report(code: abs value); } }",
    )
    .expect("an else-if statement chain whose branches end in calls is a statement");

    analyze_source(
        "verb classify(erg value: Int) -> Int { erg size = if value > 10 { 3 } else if value > 5 { 2 } else { 1 }; return size; }",
    )
    .expect("an else-if chain used as a value keeps its branch values");
}

#[test]
fn preserves_path_payload_state_across_dat_result_case_branches() {
    analyze_source(
        "enum Failure { Missing, } struct Config { erg store_path: Buffer, } verb consume_path(dat path: Buffer) { drop(path); } verb inspect_case(erg result: Result[Config, Failure]) -> Int { return case dat result { Result.Ok(command) => { consume_path(path: dat command.store_path); return 0; }, Result.Err(_) => 1, }; }",
    )
    .expect("a moved aggregate field must not corrupt the enclosing case join state");
}

#[test]
fn rejects_invalid_nested_call_contracts() {
    let invalid_role = analyze_source(
        "verb update(ins slot: Int) { } verb main() { erg value = 0; if true { update(slot: abs value); } }",
    )
    .expect_err("invalid nested ownership marker must fail");
    assert!(matches!(invalid_role.kind, SemanticErrorKind::InvalidArgumentRole { .. }));

    let missing_argument = analyze_source(
        "verb update(erg slot: Int) { } verb main() { if true { update(other: 1); } }",
    )
    .expect_err("unknown nested argument name must fail");
    assert!(matches!(missing_argument.kind, SemanticErrorKind::UnknownParameter { .. }));

    let unknown_verb = analyze_source("verb main() { if true { missing(); } }")
        .expect_err("unknown nested verb must fail");
    assert!(
        matches!(unknown_verb.kind, SemanticErrorKind::UnknownVerb { name } if name == "missing")
    );

    let incompatible_try = analyze_source(
        "enum IoError { Failed, } verb produce() -> Result[Int, IoError] { return Ok(1); } verb main() -> Int { if true { produce()?; } return 0; }",
    )
    .expect_err("nested try must match the enclosing return type");
    assert!(
        matches!(incompatible_try.kind, SemanticErrorKind::TypeMismatch { callee, .. } if callee == "?")
    );
}

#[test]
fn validates_call_roles_and_rejects_ambiguous_positional_calls() {
    let invalid_abs = analyze_source(
        "verb inspect_view(abs view: Buffer) { inspect(view); } verb caller() { erg buffer = make(); inspect_view(buffer); }",
    )
    .expect_err("an owner must not be passed as an abs binding without ref");
    assert!(
        matches!(invalid_abs.kind, SemanticErrorKind::InvalidArgumentRole { parameter, .. } if parameter == "view")
    );

    let ambiguous = analyze_source(
        "verb merge_buffers(erg destination: Buffer, erg source: Buffer) { } verb caller() { erg first = make(); erg second = make(); merge_buffers(first, second); }",
    )
    .expect_err("same-role same-type positional calls must be labeled");
    assert!(
        matches!(ambiguous.kind, SemanticErrorKind::AmbiguousPositionalCall { callee } if callee == "merge_buffers")
    );
}

#[test]
fn moves_returned_owners_out_of_the_function() {
    let model = analyze_source("verb create() -> Buffer { erg buffer = make(); return buffer; }")
        .expect("returning an owner should transfer ownership");
    assert!(matches!(model.bindings[0].ownership, OwnershipState::Moved));
}

#[test]
fn moves_grouped_owners_out_of_the_function_scope() {
    let model = analyze_source("verb create() -> Buffer { erg buffer = make(); return (buffer); }")
        .expect("grouped owner return should transfer ownership");
    assert_eq!(model.bindings[0].ownership, OwnershipState::Moved);
    assert!(
        model.return_unwind_plans[0].scopes[0]
            .actions
            .iter()
            .all(|action| !matches!(action, CleanupAction::DropBinding { binding_index: 0 }))
    );
}

#[test]
fn rejects_borrowed_returns() {
    let returned_binding = analyze_source(
        "verb broken(erg buffer: Buffer) -> Buffer { abs view = ref buffer; return view; }",
    )
    .expect_err("an abs binding must not escape through return");
    assert!(
        matches!(returned_binding.kind, SemanticErrorKind::BorrowedReturn { name } if name == "view")
    );

    let returned_expression =
        analyze_source("verb broken(erg buffer: Buffer) -> Buffer { return ref buffer; }")
            .expect_err("a temporary borrow must not escape through return");
    assert!(matches!(returned_expression.kind, SemanticErrorKind::BorrowedReturn { .. }));
}

#[test]
fn rejects_borrows_hidden_by_expression_grouping() {
    let error = analyze_source("verb main() -> Buffer { erg value = make(); return (ref value); }")
        .expect_err("grouped borrow must not escape");

    assert!(matches!(error.kind, SemanticErrorKind::BorrowedReturn { .. }));
}

/// REQ-OWN-0024
#[test]
fn transfers_ownership_when_initializing_an_erg_binding() {
    let error = analyze_source(
        "verb broken() { erg source = make(); erg target = source; inspect(source); }",
    )
    .expect_err("the initializer must move the source owner");
    assert!(matches!(error.kind, SemanticErrorKind::UseAfterMove { name } if name == "source"));

    let error = analyze_source(
        "verb broken(erg source: Buffer) { abs view = ref source; erg target = source; }",
    )
    .expect_err("a frozen owner must not initialize another owner");
    assert!(matches!(error.kind, SemanticErrorKind::MoveFrozen { name, .. } if name == "source"));
}

#[test]
fn rejects_mutation_while_an_owner_is_frozen() {
    let error = analyze_source(
        "verb broken(erg buffer: Buffer) { abs view = ref buffer; buffer = make(); }",
    )
    .expect_err("frozen owners must not be mutated");
    assert!(matches!(error.kind, SemanticErrorKind::MutateFrozen { name, .. } if name == "buffer"));
}

#[test]
fn passes_shared_borrows_to_known_nested_calls() {
    analyze_source(
        "verb inspect_view(abs view: Buffer) { inspect(abs view); } verb caller(erg buffer: Buffer) { abs view = ref buffer; inspect_view(abs view); }",
    )
    .expect("an active shared borrow should pass to an abs parameter");
}

#[test]
fn rejects_borrow_storage_in_a_longer_lived_owner() {
    let error = analyze_source(
        "verb broken(erg buffer: Buffer) { abs view = ref buffer; erg stored = view; }",
    )
    .expect_err("an abs binding must not initialize a longer-lived owner");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidOwnerInitializer { name } if name == "view")
    );
}

/// REQ-CLEAN-0006, REQ-CLEAN-0012
#[test]
fn plans_lifo_cleanup_and_skips_moved_bindings() {
    let model = analyze_source(
        "verb cleanup() { erg first = make(); erg second = make(); erg moved = make(); erg target = moved; drop(second); }",
    )
    .expect("cleanup plan should be generated");
    let actions = &model.cleanup_plans.last().expect("verb cleanup plan").actions;
    assert_eq!(
        actions,
        &[
            CleanupAction::DropBinding { binding_index: 3 },
            CleanupAction::DropBinding { binding_index: 0 },
        ]
    );
}

/// REQ-CLEAN-0011, REQ-CLEAN-0058, REQ-CLEAN-0063, REQ-CLEAN-0061
#[test]
fn plans_borrow_end_before_outer_owner_drop() {
    let model = analyze_source(
        "verb cleanup(erg buffer: Buffer) { { abs view = ref buffer; inspect(abs view); } }",
    )
    .expect("nested cleanup plans should be generated");
    assert_eq!(model.cleanup_plans[0].actions, vec![CleanupAction::EndBorrow { borrow_id: 0 }]);
    assert_eq!(
        model.cleanup_plans[1].actions,
        vec![CleanupAction::DropBinding { binding_index: 0 }]
    );
}

/// REQ-CLEAN-0015
#[test]
fn plans_return_unwinding_without_dropping_the_returned_owner() {
    let model = analyze_source(
        "verb early(erg first: Buffer, erg second: Buffer) -> Buffer { return first; }",
    )
    .expect("return unwind plan should be generated");
    assert_eq!(model.return_unwind_plans.len(), 1);
    assert_eq!(
        model.return_unwind_plans[0].scopes[0].actions,
        vec![CleanupAction::DropBinding { binding_index: 1 }]
    );
}

#[test]
fn plans_return_unwinding_for_literal_returns() {
    let semantic = analyze_source("verb main() -> Int { return 42; }")
        .expect("literal return should pass semantic analysis");

    assert_eq!(semantic.return_unwind_plans.len(), 1);
    assert!(semantic.return_unwind_plans[0].span.end > semantic.return_unwind_plans[0].span.start);
}

#[test]
fn plans_return_unwinding_for_call_returns() {
    let semantic = analyze_source(
        "verb helper() -> Int { return 1; } verb main() -> Int { return helper(); }",
    )
    .expect("call return should pass semantic analysis");

    assert_eq!(semantic.return_unwind_plans.len(), 2);
}

/// REQ-CLEAN-0022
#[test]
fn unwinds_nested_scopes_on_return() {
    let model = analyze_source(
        "verb early(erg outer: Buffer) -> Buffer { { erg inner = make(); return outer; } }",
    )
    .expect("nested return unwind plan should be generated");
    let scopes = &model.return_unwind_plans[0].scopes;
    assert_eq!(scopes[0].actions, vec![CleanupAction::DropBinding { binding_index: 1 }]);
    assert!(scopes[1].actions.is_empty());
}

/// REQ-CLEAN-0015
#[test]
fn plans_break_and_continue_unwinding() {
    let model = analyze_source(
        "verb controls() { loop { erg local = make(); break; } loop { erg next = make(); continue; } }",
    )
    .expect("loop exits should generate cleanup plans");
    assert_eq!(model.loop_unwind_plans[0].kind, LoopExitKind::Break);
    assert_eq!(
        model.loop_unwind_plans[0].scopes[0].actions,
        vec![CleanupAction::DropBinding { binding_index: 0 }]
    );
    assert_eq!(model.loop_unwind_plans[1].kind, LoopExitKind::Continue);
    assert_eq!(
        model.loop_unwind_plans[1].scopes[0].actions,
        vec![CleanupAction::DropBinding { binding_index: 1 }]
    );
}

#[test]
fn rejects_loop_control_outside_a_loop() {
    let break_error =
        analyze_source("verb broken() { break; }").expect_err("break outside a loop must fail");
    assert!(
        matches!(break_error.kind, SemanticErrorKind::LoopControlOutsideLoop { keyword } if keyword == "break")
    );

    let continue_error = analyze_source("verb broken() { continue; }")
        .expect_err("continue outside a loop must fail");
    assert!(
        matches!(continue_error.kind, SemanticErrorKind::LoopControlOutsideLoop { keyword } if keyword == "continue")
    );
}

#[test]
fn validates_result_returns_and_try_propagation() {
    let source = "enum IoError { Eof, Failed, } verb read() -> Result[Int, IoError] { return Result[Int, IoError].Ok(1); } verb caller() -> Result[Int, IoError] { return read()?; }";
    analyze_source(source).expect("compatible Result values should support try propagation");

    let invalid = "enum IoError { Eof, Failed, } verb read() -> Result[Int, IoError] { return Result[Int, IoError].Ok(1); } verb caller() -> Int { return read()?; }";
    analyze_source(invalid).expect_err("try requires a Result-returning caller");

    let wrong_result = "enum IoError { Eof, Failed, } enum OtherError { Failed, } verb broken() -> Result[Int, IoError] { return Result[Int, OtherError].Ok(1); }";
    analyze_source(wrong_result).expect_err("Result error types must match");
}

#[test]
fn infers_short_result_constructors_from_return_and_binding_contexts() {
    analyze_source(
        "enum IoError { Failed, } verb consume(dat result: Result[Int, IoError]) { } verb success() -> Result[Int, IoError] { erg result: Result[Int, IoError] = Ok(1); drop(result); consume(result: Ok(2)); return case 0 { 0 => Ok(3), _ => Err(IoError.Failed), }; } verb failure() -> Result[Int, IoError] { return Err(IoError.Failed); }",
    )
    .expect("short Result constructors should use return, binding, argument, and case types");
}

#[test]
fn rejects_ambiguous_and_mismatched_short_result_constructors() {
    let ambiguous = analyze_source("verb broken() -> Int { return Ok(1); }")
        .expect_err("Ok without a Result context must be rejected");
    assert!(matches!(
        ambiguous.kind,
        SemanticErrorKind::UnresolvedResultConstructor { constructor } if constructor == "Ok"
    ));

    let mismatched = analyze_source(
        "enum IoError { Failed, } verb broken() -> Result[Int, IoError] { return Ok(\"bad\"); }",
    )
    .expect_err("the Ok payload must match Result's success type");
    assert!(matches!(
        mismatched.kind,
        SemanticErrorKind::EnumVariantArgumentTypeMismatch { variant, .. } if variant == "Ok"
    ));
}
