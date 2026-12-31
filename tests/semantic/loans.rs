use actus::ast::Role;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{AccessState, OwnershipState, SemanticErrorKind, analyze};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let source = format!("unsafe extern \"C\" verb inspect(abs view: Buffer); {source}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

/// REQ-VIEW-0003, REQ-CLEAN-0011, REQ-VIEW-0029, REQ-OWN-0054, REQ-VIEW-0055
#[test]
fn accepts_explicit_ins_call_and_restores_the_owner() {
    let model = analyze_source(
        "verb mutate(ins buffer: Buffer) { } verb main() { erg buffer = Buffer[1]; mutate(buffer: ins buffer); inspect(view: abs buffer); }",
    )
    .expect("exclusive call should pass");
    assert_eq!(model.exclusive_loans.len(), 1);
    assert_eq!(model.exclusive_loans[0].id, 0);
    assert_eq!(model.exclusive_loans[0].owner, "buffer");
    assert_eq!(model.bindings[1].role, Role::Erg);
    assert_eq!(model.bindings[1].ownership, OwnershipState::Active);
    assert_eq!(model.bindings[1].access, AccessState::Mutable);
    assert!(model.cleanup_plans[0].actions.iter().all(|action| {
        !matches!(action, actus::semantic::CleanupAction::DropBinding { binding_index: 0 })
    }));
}

/// REQ-VIEW-0029, REQ-VIEW-0080, REQ-VIEW-0081
#[test]
fn accepts_abs_and_ins_indexed_slot_views() {
    analyze_source(
        "verb inspect_slot(abs slot: Int) { } verb mutate_slot(ins slot: Int) { } verb main(erg values: Array[Int, 4]) { inspect_slot(slot: abs values[1]); mutate_slot(slot: ins values[2]); inspect_slot(slot: abs values[3]); }",
    )
    .expect("indexed abs and ins views should preserve the array owner");
}

/// REQ-VIEW-0080
#[test]
fn restores_array_access_after_an_indexed_ins_loan() {
    let model = analyze_source(
        "verb mutate_slot(ins slot: Int) { } verb main(erg values: Array[Int, 4]) { mutate_slot(slot: ins values[2]); values[2] = 7; }")
        .expect("the array should become mutable after the slot loan returns");
    let values = model.bindings.iter().find(|binding| binding.name == "values").unwrap();
    assert_eq!(values.access, AccessState::Mutable);
    assert_eq!(values.ownership, OwnershipState::Active);
}

/// REQ-VIEW-0036, REQ-VIEW-0080
#[test]
fn rejects_aliasing_indexed_slot_loans_from_one_array() {
    let error = analyze_source(
        "verb merge_slots(ins left: Int, ins right: Int) { } verb main(erg values: Array[Int, 4]) { merge_slots(left: ins values[0], right: ins values[1]); }")
        .expect_err("two exclusive indexed slots from one array must not alias");
    assert!(
        matches!(error.kind, SemanticErrorKind::ExclusiveLoanAlias { name } if name == "values")
    );
}

/// REQ-VIEW-0036, REQ-VIEW-0054, REQ-VIEW-0080
#[test]
fn rejects_ins_indexed_slot_from_abs_array() {
    let error = analyze_source(
        "verb mutate_slot(ins slot: Int) { } verb main(abs values: Array[Int, 4]) { mutate_slot(slot: ins values[0]); }")
        .expect_err("an abs array cannot provide an exclusive indexed slot");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidArgumentRole { parameter, .. } if parameter == "slot")
    );
}

/// REQ-VIEW-0051, REQ-VIEW-0052
#[test]
fn allows_nested_ins_forwarding() {
    analyze_source(
        "verb inner(ins buffer: Buffer) { } verb outer(ins buffer: Buffer) { inner(buffer: ins buffer); }",
    )
    .expect("an instrumental parameter may be forwarded sequentially");
}

/// REQ-VIEW-0050, REQ-VIEW-0051, REQ-VIEW-0052
#[test]
fn forwards_ins_through_multiple_named_helpers() {
    let model = analyze_source(
        "verb inner(ins buffer: Buffer) -> Int { return 0; } verb middle(ins buffer: Buffer) -> Int { return inner(buffer: ins buffer); } verb outer(ins buffer: Buffer) -> Int { return middle(buffer: ins buffer); }",
    )
    .expect("nested helpers should forward the exclusive loan");
    assert_eq!(model.exclusive_loans.iter().map(|loan| loan.id).collect::<Vec<_>>(), vec![0, 1]);
}

/// REQ-VIEW-0055
#[test]
fn joins_case_branches_after_sequential_exclusive_loans() {
    analyze_source(
        "enum Color { Red, Green, } verb mutate(ins buffer: Buffer) { } verb main(erg color: Color) { erg buffer = Buffer[1]; case abs color { Color.Red => { mutate(buffer: ins buffer); }, Color.Green => { mutate(buffer: ins buffer); }, }; inspect(view: abs buffer); }",
    )
    .expect("case branch snapshots should restore the owner after each loan");
}

/// REQ-VIEW-0048
#[test]
fn requires_explicit_ins_at_the_call_site() {
    let error = analyze_source(
        "verb mutate(ins buffer: Buffer) { } verb main() { erg buffer = Buffer[1]; mutate(buffer: buffer); }",
    )
    .expect_err("ins must be visible at the call site");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidArgumentRole { parameter, .. } if parameter == "buffer")
    );
}

/// REQ-VIEW-0048, REQ-VIEW-0054, REQ-VIEW-0068
#[test]
fn rejects_ins_from_an_abs_binding() {
    let error = analyze_source(
        "verb mutate(ins buffer: Buffer) { } verb main(abs view: Buffer) { mutate(buffer: ins view); }",
    )
    .expect_err("an abs binding cannot become an exclusive loan");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidArgumentRole { .. }));
}

/// REQ-VIEW-0031, REQ-VIEW-0053
#[test]
fn rejects_duplicate_ins_and_ins_abs_aliases() {
    let duplicate = analyze_source(
        "verb merge(ins left: Buffer, ins right: Buffer) { } verb main() { erg buffer = Buffer[1]; merge(left: ins buffer, right: ins buffer); }",
    )
    .expect_err("one root cannot receive two exclusive loans");
    assert!(
        matches!(duplicate.kind, SemanticErrorKind::ExclusiveLoanAlias { name } if name == "buffer")
    );

    let mixed = analyze_source(
        "verb merge(ins target: Buffer, abs view: Buffer) { } verb main() { erg buffer = Buffer[1]; merge(target: ins buffer, view: abs buffer); }",
    )
    .expect_err("exclusive and shared access cannot alias");
    assert!(
        matches!(mixed.kind, SemanticErrorKind::ExclusiveLoanAlias { name } if name == "buffer")
    );
}

#[test]
fn rejects_shared_alias_during_writable_volatile_loan() {
    let error = analyze_source(
        "meta repr(C) meta volatile struct Registers { status: u32, } verb merge(ins target: VolatileWriteAddress[Registers], abs view: VolatileWriteAddress[Registers]) { } verb main(erg address: VolatileWriteAddress[Registers]) { merge(target: ins address, view: abs address); }",
    )
    .expect_err("a writable volatile loan must reject a shared alias");
    assert!(
        matches!(error.kind, SemanticErrorKind::ExclusiveLoanAlias { name } if name == "address")
    );
}

/// REQ-VIEW-0030, REQ-VIEW-0056
#[test]
fn rejects_ins_loan_escape_through_owner_initialization_and_return() {
    let initialized = analyze_source("verb broken(ins input: Buffer) { erg stored = input; }")
        .expect_err("an ins loan must not initialize an escaping owner");
    assert!(matches!(
        initialized.kind,
        SemanticErrorKind::EscapingLoan { ref name } if name == "input"
    ));

    let returned = analyze_source("verb broken(ins input: Buffer) -> Buffer { return input; }")
        .expect_err("an ins loan must not escape through a return");
    assert!(matches!(
        returned.kind,
        SemanticErrorKind::EscapingLoan { ref name } if name == "input"
    ));
    assert_eq!(actus::diagnostics::semantic_diagnostic(&returned).code(), "E1082");
}

/// REQ-VIEW-0048, REQ-OWN-0053, REQ-OWN-0054
#[test]
fn rejects_ins_loan_as_owner_or_dat_transfer_argument() {
    let owner = analyze_source(
        "verb accept(erg input: Buffer) { } verb main() { erg buffer = Buffer[1]; accept(input: ins buffer); }",
    )
    .expect_err("an ins loan must not become an erg argument");
    assert!(matches!(
        owner.kind,
        SemanticErrorKind::InvalidArgumentRole { parameter, .. } if parameter == "input"
    ));

    let transfer = analyze_source(
        "verb consume(dat input: Buffer) { } verb main(ins buffer: Buffer) { consume(input: buffer); }",
    )
    .expect_err("an ins loan must not become a dat transfer");
    assert!(matches!(
        transfer.kind,
        SemanticErrorKind::EscapingLoan { name } if name == "buffer"
    ));

    let field_transfer = analyze_source(
        "struct Holder { erg payload: Buffer, } verb consume(dat input: Buffer) { } verb main(ins holder: Holder) { consume(input: holder.payload); }",
    )
    .expect_err("an ins loan field must not become a dat transfer");
    assert!(matches!(
        field_transfer.kind,
        SemanticErrorKind::EscapingLoan { name } if name == "holder"
    ));
}

/// REQ-VIEW-0003, REQ-VIEW-0049, REQ-VIEW-0050, REQ-VIEW-0055
#[test]
fn assigns_deterministic_loan_ids_and_resumes_each_call_once() {
    let model = analyze_source(
        "verb mutate(ins buffer: Buffer) { } verb main() { erg first = Buffer[1]; erg second = Buffer[1]; mutate(buffer: ins first); mutate(buffer: ins second); inspect(view: abs first); inspect(view: abs second); }",
    )
    .expect("sequential exclusive calls should pass");
    assert_eq!(model.exclusive_loans.iter().map(|loan| loan.id).collect::<Vec<_>>(), vec![0, 1]);
    assert!(model.bindings.iter().skip(1).all(|binding| {
        binding.ownership == OwnershipState::Active && binding.access == AccessState::Mutable
    }));
}

const LENDING_PRELUDE: &str = "verb update(ins slot: Buffer, erg n: Int) { append(ins slot, 7u8); } \
     verb update_late(erg n: Int, ins slot: Buffer) { append(ins slot, 7u8); } \
     verb bump(ins b: Buffer) -> Int { append(ins b, 1u8); return 1; } \
     verb peek(abs b: Buffer) -> Int { return 1; } \
     verb take(dat b: Buffer) -> Int { return 1; } \
     struct Pair { erg a: Buffer, erg b: Buffer, } \
     verb touch(ins slot: Buffer, erg n: Int) { append(ins slot, 7u8); } ";

fn analyze_lending(
    main_body: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    analyze_source(&format!("{LENDING_PRELUDE} verb main() -> Int {{ {main_body} return 0; }}"))
}

fn assert_loan_alias(
    result: Result<actus::semantic::SemanticModel, actus::semantic::SemanticError>,
    owner: &str,
) {
    let error = result.expect_err("the lent owner must not be written inside the call");
    assert!(
        matches!(&error.kind, SemanticErrorKind::ExclusiveLoanAlias { name } if name == owner),
        "unexpected error: {:?}",
        error.kind
    );
}

/// REQ-VIEW-0046, REQ-VIEW-0047, BUG-0144
#[test]
fn rejects_assignment_to_the_lent_owner_in_a_later_argument() {
    assert_loan_alias(
        analyze_lending(
            "erg value: Buffer = Buffer[1]; update(slot: ins value, n: if true { value = Buffer[2]; 1 } else { 2 });",
        ),
        "value",
    );
}

/// REQ-VIEW-0046, REQ-VIEW-0047, BUG-0144
#[test]
fn rejects_assignment_to_the_lent_owner_in_an_earlier_argument() {
    assert_loan_alias(
        analyze_lending(
            "erg value: Buffer = Buffer[1]; update_late(n: if true { value = Buffer[2]; 1 } else { 2 }, slot: ins value);",
        ),
        "value",
    );
}

/// REQ-VIEW-0046, BUG-0144
#[test]
fn rejects_mutation_of_the_lent_owner_in_another_argument() {
    assert_loan_alias(
        analyze_lending(
            "erg value: Buffer = Buffer[1]; update(slot: ins value, n: if true { append(ins value, 1u8); 1 } else { 2 });",
        ),
        "value",
    );
}

/// REQ-VIEW-0046, BUG-0144
#[test]
fn rejects_a_second_ins_loan_of_the_lent_owner_in_another_argument() {
    assert_loan_alias(
        analyze_lending(
            "erg value: Buffer = Buffer[1]; update(slot: ins value, n: bump(b: ins value));",
        ),
        "value",
    );
}

/// REQ-VIEW-0046, BUG-0144
#[test]
fn keeps_rejecting_a_dat_move_of_the_lent_owner_in_another_argument() {
    let error = analyze_lending(
        "erg value: Buffer = Buffer[1]; update(slot: ins value, n: take(b: dat value));",
    )
    .expect_err("a lent owner cannot be moved inside the call");
    assert!(
        matches!(&error.kind, SemanticErrorKind::InvalidArgumentRole { parameter, .. } if parameter == "slot"),
        "unexpected error: {:?}",
        error.kind
    );
}

/// REQ-VIEW-0046, BUG-0144
#[test]
fn accepts_an_abs_read_with_a_scalar_result_in_another_argument() {
    analyze_lending(
        "erg value: Buffer = Buffer[1]; update(slot: ins value, n: peek(b: abs value));",
    )
    .expect("a read that holds no view does not write the lent owner");
}

/// REQ-VIEW-0046, BUG-0144
#[test]
fn accepts_a_write_to_a_disjoint_field_of_the_lent_root() {
    analyze_lending(
        "erg s: Pair = Pair { a: Buffer[1], b: Buffer[1] }; touch(slot: ins s.a, n: bump(b: ins s.b));",
    )
    .expect("a field that the loan does not cover stays writable");
}

/// REQ-VIEW-0046, BUG-0144, BUG-0145
#[test]
fn accepts_a_write_in_an_if_value_argument_to_a_field_the_loan_does_not_cover() {
    analyze_lending(
        "erg s: Pair = Pair { a: Buffer[1], b: Buffer[1] }; touch(slot: ins s.a, n: if true { s.b = Buffer[2]; 1 } else { 2 });",
    )
    .expect("the write is to a field that the loan does not cover");
}

/// REQ-VIEW-0046, BUG-0144
#[test]
fn rejects_a_write_to_the_lent_field_path_in_another_argument() {
    assert_loan_alias(
        analyze_lending(
            "erg s: Pair = Pair { a: Buffer[1], b: Buffer[1] }; touch(slot: ins s.a, n: if true { s.a = Buffer[2]; 1 } else { 2 });",
        ),
        "s",
    );
}

/// Verbs that observe one participant and receive another in the same call.
const OBSERVE_AND_TAKE: &str = "struct Pair { erg a: Buffer, erg b: Buffer, } \
     verb look_take(abs seen: Buffer, dat taken: Buffer) -> Int { drop(taken); return 0; } \
     verb take_look(dat taken: Buffer, abs seen: Buffer) -> Int { drop(taken); return 0; } \
     verb look_own(abs seen: Buffer, erg owned: Buffer) -> Int { drop(owned); return 0; } \
     verb pair_take(abs seen: Pair, dat taken: Buffer) -> Int { drop(taken); return 0; } \
     verb field_pair(abs seen: Buffer, dat taken: Pair) -> Int { drop(taken); return 0; } \
     verb numbers(abs seen: Int, erg owned: Int) -> Int { return seen + owned; }";

fn analyze_observing(
    main_body: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    analyze_source(&format!(
        "{OBSERVE_AND_TAKE} verb main() -> Int {{ erg x: Buffer = Buffer[2]; \
         erg p = Pair {{ a: Buffer[1], b: Buffer[1], }}; {main_body} return 0; }}"
    ))
}

/// REQ-VIEW-0097, REQ-VIEW-0079, BUG-0210
#[test]
fn rejects_a_participant_observed_and_handed_over_in_one_call() {
    for (label, call, name, role) in [
        ("abs then dat", "erg n = look_take(seen: abs x, taken: dat x);", "x", "dat"),
        ("dat then abs", "erg n = take_look(taken: dat x, seen: abs x);", "x", "dat"),
        ("abs then erg", "erg n = look_own(seen: abs x, owned: erg x);", "x", "erg"),
        (
            "whole observed, field handed over",
            "erg n = pair_take(seen: abs p, taken: dat p.a);",
            "p",
            "dat",
        ),
        (
            "field observed, whole handed over",
            "erg n = field_pair(seen: abs p.a, taken: dat p);",
            "p",
            "dat",
        ),
        ("same field", "erg n = look_take(seen: abs p.a, taken: dat p.a);", "p", "dat"),
    ] {
        let error = analyze_observing(call).expect_err(label);
        assert!(
            matches!(&error.kind, SemanticErrorKind::ObservedAndHandedOver(found, by)
                if found == name && by == role),
            "{label}: {:?}",
            error.kind
        );
        assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1065", "{label}");
    }
}

/// REQ-VIEW-0097, BUG-0210
#[test]
fn accepts_disjoint_fields_other_participants_and_scalars_in_one_call() {
    for (label, call) in [
        ("disjoint fields", "erg n = look_take(seen: abs p.a, taken: dat p.b);"),
        (
            "other participants",
            "erg y: Buffer = Buffer[1]; erg n = look_take(seen: abs x, taken: dat y);",
        ),
        ("scalars are values", "erg k: Int = 3; erg n = numbers(seen: abs k, owned: erg k);"),
    ] {
        analyze_observing(call).unwrap_or_else(|error| panic!("{label}: {:?}", error.kind));
    }
}

/// What an action observes or is lent is held when it acts: no argument has handed it over,
/// whatever its depth, and another field may have left.
///
/// REQ-OWN-0131
/// GitHub issue #387
#[test]
fn a_place_that_an_argument_hands_over_is_not_observed() {
    let declared = "struct Pair { erg a: Buffer, erg b: Buffer, n: Int, } \
        struct Deep { erg p: Pair, erg q: Pair, } \
        role Look { verb look(abs self: Self, erg n: Int) -> Int; } \
        perform Look for Buffer { verb look(abs self: Buffer, erg n: Int) -> Int { return n; } } \
        perform Look for Pair { verb look(abs self: Pair, erg n: Int) -> Int { return n; } } \
        verb eat(dat b: Buffer) -> Int { return 1; } verb own(erg b: Buffer) -> Int { return 1; } \
        verb any[T](dat b: T) -> Int { return 1; } \
        verb see(abs b: Buffer, erg n: Int) -> Int { return n; } \
        verb last(erg n: Int, abs b: Buffer) -> Int { return n; } \
        verb lent(ins b: Buffer, erg n: Int) -> Int { return n; } \
        verb both(abs b: Buffer, abs c: Buffer, erg n: Int) -> Int { return n; } \
        verb gen[T](abs b: T, erg n: Int) -> Int { return n; } \
        verb bound[T: Look](abs b: T, erg n: Int) -> Int { return look(self: abs b, n: n); } \
        verb dynamic_look(abs b: dynamic Look, erg n: Int) -> Int { return look(self: abs b, n: n); }";
    let actions = [
        ("see(b: abs SEEN, n: LEFT)", "E1016"),
        ("last(n: LEFT, b: abs SEEN)", "E1005"),
        ("lent(b: ins SEEN, n: LEFT)", "E1016"),
        ("lent(n: LEFT, b: ins SEEN)", "E1005"),
        ("both(b: abs SEEN, c: abs SEEN, n: LEFT)", "E1016"),
        ("gen(b: abs SEEN, n: LEFT)", "E1016"),
        ("bound(b: abs SEEN, n: LEFT)", "E1016"),
        ("dynamic_look(b: abs SEEN, n: LEFT)", "E1016"),
        ("look(self: abs SEEN, n: LEFT)", "E1016"),
        ("see(b: abs SEEN, n: see(b: abs SEEN, n: 2 + LEFT))", "E1016"),
        ("crc32(buffer: abs SEEN, start: 0, end: LEFT)", "E1016"),
        ("crc32_matches(buffer: abs SEEN, start: 0, end: 1, expected: LEFT)", "E1016"),
        (
            "validate_fixed_frame(buffer: abs SEEN, little: 0, version_offset: 0, expected_version: 1, \
             payload_offset: 1, payload_length: 1, checksum_start: 0, checksum_end: 1, \
             checksum_offset: LEFT)",
            "E1016",
        ),
        (
            "0); abs part = ref raw_slice(buffer: abs SEEN, start: 0, length: LEFT); \
             println(int: buffer_length(buffer: abs part)",
            "E1016",
        ),
    ];
    let judged = |body: &str| {
        let source = format!(
            "{declared} verb main() {{ erg x = Buffer[2]; \
             erg d = Deep {{ p: Pair {{ a: Buffer[1], b: Buffer[1], n: 1, }}, \
             q: Pair {{ a: Buffer[1], b: Buffer[1], n: 1, }}, }}; {body} }}"
        );
        match analyze_source(&source) {
            Ok(_) => "accepted".to_owned(),
            Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
        }
    };
    for (action, expected) in actions {
        for (seen, left, held) in [
            ("x", "eat(b: dat x)", false),
            ("d.p.a", "eat(b: dat d.p.a)", false),
            ("d.p.a", "own(b: erg d.p.a)", false),
            ("d.p.a", "any(b: dat d.p)", false),
            ("d.p.a", "eat(b: dat d.p.b)", true),
            ("d.p.a", "any(b: dat d.q)", true),
        ] {
            let call = action.replace("SEEN", seen).replace("LEFT", left);
            let expected = if held { "accepted" } else { expected };
            assert_eq!(judged(&format!("println(int: {call});")), expected, "{call}");
        }
    }
    for (body, expected) in [
        ("println(int: gen(b: abs d.p, n: eat(b: dat d.p.a)));", "E1016"),
        ("println(int: look(self: abs d.p, n: eat(b: dat d.p.a)));", "E1016"),
        ("println(int: gen(b: abs d.p, n: eat(b: dat d.q.a)));", "accepted"),
        ("println(int: gen(b: abs d.p.n, n: any(b: dat d.p)));", "accepted"),
        ("println(int: d.p.n + any(b: dat d.p));", "accepted"),
    ] {
        assert_eq!(judged(body), expected, "{body}");
    }
}

/// An operator observes its operands when it acts, and a part of what a call lent is held as long
/// as what the call was given.
///
/// REQ-OWN-0131, REQ-OWN-0123
/// GitHub issue #387
#[test]
fn an_operator_observes_what_is_still_held() {
    let declared = "enum Side { Left, Right, } struct Sides { erg a: Side, erg b: Side, } \
        struct Pair { erg a: Buffer, erg b: Buffer, } \
        verb turn(dat side: Side) -> Side { return side; } verb eat(dat b: Buffer) -> Int { return 1; } \
        verb side(abs s: Side) -> abs Side { return s; } \
        verb pair(abs p: Pair) -> abs Pair { return p; } verb pairs(dat p: Pair) -> Int { return 1; } ";
    for (body, expected) in [
        ("if a == turn(side: dat a) { }", "E1016"),
        ("if (a) != turn(side: dat a) { }", "E1016"),
        ("if s.a == turn(side: dat s.a) { }", "E1016"),
        ("if side(s: abs s.a) == turn(side: dat s.a) { }", "E1016"),
        ("if turn(side: dat s.a) == s.a { }", "E1005"),
        ("if s.a == turn(side: dat s.b) { }", "accepted"),
        ("if side(s: abs s.a) == turn(side: dat s.b) { }", "accepted"),
        ("if (if true { s.a } else { s.a }) == turn(side: dat s.b) { }", "accepted"),
        ("println(int: pair(p: abs p).a[pairs(p: dat p)]);", "E1005"),
        ("println(int: pair(p: abs p).a[eat(b: dat p.a)]);", "E1005"),
        ("println(int: pair(p: abs p).a[eat(b: dat x)]);", "accepted"),
        ("println(int: p.a[eat(b: dat p.a)]);", "E1005"),
        ("println(int: p.a[eat(b: dat p.b)]);", "accepted"),
    ] {
        let source = format!(
            "{declared} verb main() {{ erg a = Side.Left; erg x = Buffer[1]; \
             erg s = Sides {{ a: Side.Left, b: Side.Right, }}; \
             erg p = Pair {{ a: Buffer[1], b: Buffer[1], }}; {body} }}"
        );
        let code = analyze_source(&source)
            .err()
            .map(|error| actus::diagnostics::semantic_diagnostic(&error).code().to_owned());
        assert_eq!(code.as_deref().unwrap_or("accepted"), expected, "{body}");
    }
}

/// Verbs that lend or view a whole `Pair` next to one of its fields.
const WHOLE_AND_FIELD: &str = "struct Pair { erg a: Buffer, erg b: Buffer, } \
     struct Rows { erg items: Array[Buffer, 2], erg name: Buffer, } \
     verb ins_look(ins whole: Pair, abs seen: Buffer) -> Int { return 0; } \
     verb look_ins(abs seen: Buffer, ins whole: Pair) -> Int { return 0; } \
     verb ins_field(ins part: Buffer, abs whole: Pair) -> Int { return 0; } \
     verb lend(ins whole: Pair, erg n: Int) -> Int { return 0; } \
     verb lend_part(ins part: Buffer, erg n: Int) -> Int { return 0; } \
     verb slot_and_name(ins slot: Buffer, abs name: Buffer) -> Int { return 0; } \
     verb two_fields(ins a: Buffer, ins b: Buffer) -> Int { return 0; }";

fn analyze_whole_and_field(
    call: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    analyze_source(&format!(
        "{WHOLE_AND_FIELD} verb main() -> Int {{ erg p = Pair {{ a: Buffer[1], b: Buffer[1], }}; \
         erg r = Rows {{ items: Array[Buffer, 2](), name: Buffer[1], }}; erg n = {call}; return 0; }}"
    ))
}

/// REQ-VIEW-0053, BUG-0213
#[test]
fn a_loan_of_the_whole_binding_overlaps_a_view_or_loan_of_its_field() {
    for call in [
        "ins_look(whole: ins p, seen: abs p.a)",
        "look_ins(seen: abs p.a, whole: ins p)",
        "ins_field(part: ins p.a, whole: abs p)",
    ] {
        assert_loan_alias(analyze_whole_and_field(call), "p");
    }
}

/// REQ-VIEW-0046, BUG-0213
#[test]
fn a_write_to_a_field_or_the_whole_of_a_lent_binding_overlaps_the_loan() {
    for call in [
        "lend(whole: ins p, n: if true { p.a = Buffer[3]; 1 } else { 2 })",
        "lend(whole: ins p, n: if true { append(ins p.a, 1u8); 1 } else { 2 })",
        "lend_part(part: ins p.a, n: if true { p = Pair { a: Buffer[1], b: Buffer[1], }; 1 } else { 2 })",
    ] {
        assert_loan_alias(analyze_whole_and_field(call), "p");
    }
}

/// REQ-VIEW-0053, REQ-VIEW-0046, REQ-VIEW-0097
#[test]
fn every_two_arguments_name_two_places() {
    let verbs = "struct Row { n: Int, erg b: Buffer, } \
        struct Table { rows: Array[Option[Row], 2], more: Array[Option[Row], 2], count: Int, seen: Array[Int, 3], erg a: Buffer, erg b: Buffer, } \
        verb two(ins x: Array[Option[Row], 2], abs y: Option[Row]) -> Int { return 0; } \
        verb one(ins x: Option[Row], abs y: Option[Row]) -> Int { return 0; } \
        verb back(abs y: Option[Row], ins x: Array[Option[Row], 2]) -> Int { return 0; } \
        verb three(ins x: Buffer, abs y: Buffer, abs z: Buffer) -> Int { return 0; } \
        verb last(abs y: Buffer, abs z: Buffer, ins x: Buffer) -> Int { return 0; } \
        verb count(ins t: Table, abs n: Int) -> Int { return n; } \
        verb sum(ins x: Array[Int, 3], abs n: Int) -> Int { return n; } \
        verb wrote(ins x: Array[Option[Row], 2], erg n: Int) -> Int { return n; } ";
    let analyzed = |call: &str| {
        analyze_source(&format!(
            "{verbs} verb f(ins t: Table) -> Int {{ return {call}; }} verb main() -> Int {{ return 0; }}"
        ))
    };
    for call in [
        "two(x: ins t.rows, y: abs t.rows[0])",
        "two(x: ins t.rows, y: abs t.rows[t.count])",
        "back(y: abs t.rows[0], x: ins t.rows)",
        "one(x: ins t.rows[0], y: abs t.rows[1])",
        "three(x: ins t.a, y: abs t.b, z: abs t.a)",
        "last(y: abs t.a, z: abs t.b, x: ins t.a)",
        "wrote(x: ins t.rows, n: if true { t.rows[0] = Option[Row].None; 1 } else { 2 })",
    ] {
        assert_loan_alias(analyzed(call), "t");
    }
    for call in [
        "two(x: ins t.rows, y: abs t.more[0])",
        "one(x: ins t.rows[0], y: abs t.more[0])",
        "three(x: ins t.a, y: abs t.b, z: abs t.b)",
        "count(t: ins t, n: t.count)",
        "count(t: ins t, n: abs t.seen[1])",
        "sum(x: ins t.seen, n: t.seen[1])",
        "wrote(x: ins t.rows, n: if true { t.more[0] = Option[Row].None; 1 } else { 2 })",
    ] {
        analyzed(call).unwrap_or_else(|error| panic!("{call}: {:?}", error.kind));
    }
}

/// REQ-VIEW-0046, REQ-VIEW-0053, BUG-0213
#[test]
fn disjoint_fields_and_element_places_still_do_not_overlap() {
    for call in [
        "two_fields(a: ins p.a, b: ins p.b)",
        "lend_part(part: ins p.a, n: if true { p.b = Buffer[2]; 1 } else { 2 })",
        "slot_and_name(slot: ins r.items[0], name: abs r.name)",
    ] {
        analyze_whole_and_field(call).unwrap_or_else(|error| panic!("{call}: {:?}", error.kind));
    }
}
