use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

#[test]
fn accepts_arena_capacity_and_place_with_local_provenance() {
    analyze_source(
        "struct Node { value: Int, } verb main() -> Int { erg arena: Arena[4096] = Arena[4096](); erg node = place(arena: ins arena, value: Node { value: 7, }); return node.value; }",
    )
    .expect("Arena capacity and place should be valid");
}

#[test]
fn rejects_zero_and_non_numeric_arena_capacity() {
    for source in [
        "verb main() { erg arena: Arena[0] = Arena[0](); }",
        "verb main() { erg arena: Arena[Bytes] = Arena[Bytes](); }",
    ] {
        let error = analyze_source(source).expect_err("invalid arena capacity must fail");
        assert!(matches!(error, SemanticErrorKind::InvalidArenaCapacity { .. }));
    }
}

/// REQ-VIEW-0032, REQ-VIEW-0073
#[test]
fn rejects_arena_derived_reference_escaping_through_return() {
    let error = analyze_source(
        "struct Node { value: Int, } verb leak() -> Node { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 1, }); return node; }",
    )
    .expect_err("arena-derived values must not escape their scope");
    assert!(matches!(error, SemanticErrorKind::ArenaReferenceEscape { name } if name == "node"));
}

/// REQ-VIEW-0033, REQ-VIEW-0073
#[test]
fn rejects_arena_reference_assignment_to_an_outer_scope() {
    let error = analyze_source(
        "struct Node { value: Int, } verb main() -> Int { erg outer = Node { value: 0, }; { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 1, }); outer = node; } return 0; }",
    )
    .expect_err("an arena-derived value must not enter an outer binding");
    assert!(matches!(error, SemanticErrorKind::ArenaReferenceEscape { name } if name == "outer"));
}

/// A struct that a placed value is moved into holds a copy of it.
///
/// REQ-VIEW-0032, REQ-OWN-0103
#[test]
fn returns_a_struct_that_holds_a_copy_of_a_placed_value() {
    analyze_source(
        "struct Node { value: Int, } struct Holder { inner: Node, } verb leak() -> Holder { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 1, }); return Holder { inner: node, }; }",
    )
    .expect("the struct holds a copy of the placed value");
}

/// REQ-VIEW-0034, REQ-VIEW-0074
#[test]
fn rejects_linking_values_from_two_distinct_arenas() {
    let error = analyze_source(
        "struct Node { value: Int, } verb main() -> Int { erg left: Arena[128] = Arena[128](); erg right: Arena[128] = Arena[128](); erg first = place(arena: ins left, value: Node { value: 1, }); erg second = place(arena: ins right, value: first); return 0; }",
    )
    .expect_err("values cannot be placed across arena provenance boundaries");
    assert!(matches!(error, SemanticErrorKind::CrossArenaReference { .. }));
}

/// REQ-VIEW-0074
#[test]
fn preserves_arena_provenance_through_erg_and_abs_bindings() {
    let model = analyze_source(
        "struct Node { value: Int, } verb main() -> Int { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 1, }); abs view = ref node; return view.value; }",
    )
    .expect("ins and abs references should preserve arena provenance");
    let node = model.bindings.iter().position(|binding| binding.name == "node").unwrap();
    let view = model.bindings.iter().position(|binding| binding.name == "view").unwrap();
    assert_eq!(model.arena_provenance.get(&node), model.arena_provenance.get(&view));
}

const MOVE_PRELUDE: &str = "struct Node { value: Int, } struct Holder { erg held: Arena[64], } verb take(dat arena: Arena[64]) {} verb peek(ins arena: Arena[64]) {} verb look(abs arena: Arena[64]) {} ";

fn analyze_with_prelude(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!("{MOVE_PRELUDE}verb main() {{ {body} }}"))
}

const PLACE_NODE: &str = "erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena, value: Node { value: 1, }); ";

/// REQ-VIEW-0075, REQ-VIEW-0082
#[test]
fn rejects_every_arena_move_while_a_view_is_live() {
    for (label, consume) in [
        ("dat argument", "take(arena: arena);"),
        ("owner binding", "erg other = arena;"),
        ("declared owner binding", "erg other: Arena[64] = arena;"),
        ("assignment", "erg other: Arena[64] = Arena[64](); other = arena;"),
        ("struct field", "erg holder = Holder { held: arena, };"),
        ("overwrite", "arena = Arena[64]();"),
        ("explicit drop", "drop(arena);"),
        ("nested block drop", "{ drop(arena); }"),
    ] {
        let error = analyze_with_prelude(&format!(
            "{PLACE_NODE}abs view = ref node; println(int: view.value); {consume}"
        ))
        .expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::ArenaReferenceLive { arena, reference }
                if arena == "arena" && reference == "view"),
            "{label}: {error:?}"
        );
    }
}

/// REQ-VIEW-0075, REQ-VIEW-0082
#[test]
fn rejects_an_arena_move_while_a_view_of_a_placed_value_is_live() {
    let error = analyze_with_prelude(
        "erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena, value: Node { value: 1, }); abs view = ref node; take(arena: arena); println(int: view.value);",
    )
    .expect_err("a view of a placed value is a live view of the arena");
    assert!(
        matches!(error, SemanticErrorKind::ArenaReferenceLive { reference, .. } if reference == "view")
    );
}

/// REQ-OWN-0044
#[test]
fn rejects_a_placed_value_read_after_its_arena_is_released() {
    for (label, consume) in [
        ("move", "take(arena: dat arena);"),
        ("drop", "drop(arena);"),
        ("block move", "{ erg other = arena; }"),
    ] {
        for read in ["println(int: node.value);", "abs again = ref node;", "erg copy = node;"] {
            let error =
                analyze_with_prelude(&format!("{PLACE_NODE}{consume} {read}")).expect_err(label);
            assert!(
                matches!(&error, SemanticErrorKind::ArenaReferenceReleased { arena, reference }
                    if arena == "arena" && reference == "node"),
                "{label} {read}: {error:?}"
            );
        }
    }
}

#[test]
fn rejects_the_reported_move_with_a_live_view_and_a_later_read() {
    let error = analyze_source(
        "struct Node { value: Int, } verb take(dat arena: Arena[64]) {} verb main() { erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena, value: Node { value: 1, }); abs view = ref node; take(arena: arena); println(int: view.value); }",
    )
    .expect_err("the reported program must be rejected");
    assert!(matches!(error, SemanticErrorKind::ArenaReferenceLive { arena, reference }
        if arena == "arena" && reference == "view"));
}

#[test]
fn ends_a_view_with_the_block_that_holds_it() {
    for (label, consume) in [
        ("drop", "drop(arena);"),
        ("dat argument", "take(arena: dat arena);"),
        ("owner binding", "erg other = arena;"),
    ] {
        analyze_with_prelude(&format!(
            "{PLACE_NODE}{{ abs view = ref node; println(int: view.value); }} {consume}"
        ))
        .unwrap_or_else(|error| panic!("{label}: a closed block must not block: {error:?}"));
    }
}

#[test]
fn accepts_arena_uses_that_the_adr_allows() {
    for (label, body) in [
        (
            "loan and view while a view is live",
            "abs view = ref node; peek(arena: ins arena); look(arena: abs arena); println(int: view.value);",
        ),
        ("placed value read before the drop", "println(int: node.value); drop(arena);"),
        ("placed value kept by the new owner", "erg other = arena; println(int: node.value);"),
        ("unused placed value before a move", "take(arena: dat arena);"),
        (
            "view in a nested block",
            "{ { abs view = ref node; println(int: view.value); } } drop(arena);",
        ),
        ("scope end release", "abs view = ref node; println(int: view.value);"),
    ] {
        analyze_with_prelude(&format!("{PLACE_NODE}{body}"))
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// REQ-CLEAN-0068
#[test]
fn keeps_arena_provenance_after_the_binding_is_reassigned() {
    analyze_source(
        "verb main() -> Int { erg arena = Arena[64](); arena = Arena[64](); erg slot = place(arena: ins arena, value: 1); return 0; }",
    )
    .expect("an arena binding must still place after it is reassigned");
}

/// REQ-VIEW-0076
#[test]
fn places_into_an_arena_that_a_verb_receives_as_a_parameter() {
    for role in ["ins", "erg", "dat"] {
        let source = format!(
            "verb fill({role} arena: Arena[64]) -> Int {{ erg slot = place(arena: ins arena, value: 1); return 0; }}"
        );
        analyze_source(&source)
            .unwrap_or_else(|error| panic!("{role} arena parameter must place: {error:?}"));
    }
}

/// REQ-VIEW-0077
#[test]
fn rejects_returning_a_value_placed_in_an_arena_parameter() {
    let error = analyze_source(
        "struct Node { value: Int, } verb leak(ins arena: Arena[64]) -> Node { erg node = place(arena: ins arena, value: Node { value: 1, }); return node; }",
    )
    .expect_err("a value placed in an arena parameter must not be returned");
    assert!(matches!(error, SemanticErrorKind::ArenaReferenceEscape { name } if name == "node"));
}

/// REQ-VIEW-0076, REQ-OWN-0103
#[test]
fn links_copies_of_values_of_two_arenas() {
    analyze_source(
        "struct Node { value: Int, } struct Pair { left: Node, right: Node, } verb join(ins arena: Arena[64]) -> Int { erg local: Arena[64] = Arena[64](); erg first = place(arena: ins arena, value: Node { value: 1, }); erg second = place(arena: ins local, value: Node { value: 2, }); erg pair = Pair { left: first, right: second, }; return 0; }",
    )
    .expect("a struct holds copies of values of two arenas");
}

/// A lent participant that is given a placed value whole takes the place in the arena; a field of
/// one holds a copy of it.
///
/// REQ-VIEW-0077, REQ-OWN-0103
#[test]
fn rejects_storing_a_placed_value_in_an_ins_parameter_that_outlives_the_call() {
    let source = |body: &str| {
        format!(
            "struct Node {{ value: Int, }} struct Holder {{ inner: Node, }} verb fill(ins arena: Arena[64], ins target: Node, ins holder: Holder) -> Int {{ erg node = place(arena: ins arena, value: Node {{ value: 1, }}); {body} return 0; }}"
        )
    };
    let error = analyze_source(&source("target = node;")).expect_err("whole binding");
    assert!(matches!(error, SemanticErrorKind::ArenaReferenceEscape { .. }), "{error:?}");
    analyze_source(&source("holder.inner = node;")).expect("the field holds a copy");
}

#[test]
fn hands_on_the_arena_that_an_owning_parameter_holds() {
    analyze_source("verb pass(dat held: Arena[64]) -> Arena[64] { return held; }")
        .expect("a dat arena parameter can be returned to the caller");
}

/// A program in which `node` is an owner of a `Node` and `arena` an arena.
fn analyze_placement(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!(
        "struct Node {{ erg bytes: Buffer, n: Int, }} struct Pair {{ erg left: Node, erg right: Node, }} \
         struct Plain {{ n: Int, }} \
         verb make() -> Node {{ return Node {{ bytes: Buffer[1], n: 1, }}; }} \
         verb main() {{ erg arena: Arena[256] = Arena[256](); erg node = make(); \
         erg pair = Pair {{ left: make(), right: make(), }}; erg plain = Plain {{ n: 1, }}; {body} }}"
    ))
}

/// BUG-0280, REQ-OWN-0092
#[test]
fn a_placed_participant_is_handed_over() {
    for body in [
        "erg at = place(arena: ins arena, value: dat node); println(int: at.n);",
        "erg at = place(arena: ins arena, value: dat node); node = make(); println(int: node.n);",
        "erg at = place(arena: ins arena, value: dat pair.left); println(int: pair.right.n + at.n);",
        "erg at = place(arena: ins arena, value: dat make()); println(int: at.n);",
        "erg at = place(arena: ins arena, value: make()); println(int: at.n);",
        "erg n = 4; erg at = place(arena: ins arena, value: dat n); println(int: at + n);",
        "erg n = 4; erg at = place(arena: ins arena, value: n); println(int: at + n);",
    ] {
        analyze_placement(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
    for body in [
        "erg at = place(arena: ins arena, value: dat node); println(int: at.n + node.n);",
        "erg at = place(arena: ins arena, value: dat node); drop(node);",
        "erg at = place(arena: ins arena, value: dat pair.left); println(int: pair.left.n + at.n);",
        "erg at = place(arena: ins arena, value: dat plain); println(int: at.n + plain.n);",
        "loop { erg at = place(arena: ins arena, value: dat node); println(int: at.n); }",
    ] {
        let error = analyze_placement(body).expect_err(body);
        assert!(
            matches!(
                error,
                SemanticErrorKind::UseAfterMove { .. }
                    | SemanticErrorKind::MovedInPreviousIteration { .. }
            ),
            "{body}: {error:?}"
        );
    }
}

/// BUG-0280, REQ-OWN-0092, REQ-OWN-0078
#[test]
fn a_placed_participant_is_written_with_dat() {
    for role in ["", "abs ", "erg ", "ins "] {
        let body =
            format!("erg at = place(arena: ins arena, value: {role}node); println(int: at.n);");
        let error = analyze_placement(&body).expect_err(&body);
        assert!(
            matches!(&error, SemanticErrorKind::InvalidArgumentRole { callee, parameter, .. }
                if callee == "place" && parameter == "value"),
            "{body}: {error:?}"
        );
    }
}

/// BUG-0280, REQ-OWN-0092
#[test]
fn a_participant_that_is_not_owned_is_not_placed() {
    for (role, place) in [("abs", "dat seen"), ("ins", "dat seen")] {
        let source = format!(
            "struct Node {{ erg bytes: Buffer, n: Int, }} verb keep({role} seen: Node) {{ \
             erg arena: Arena[256] = Arena[256](); \
             erg at = place(arena: ins arena, value: {place}); println(int: at.n); }}"
        );
        let error = analyze_source(&source).expect_err(role);
        assert!(
            matches!(
                error,
                SemanticErrorKind::InvalidDatArgument { .. }
                    | SemanticErrorKind::EscapingLoan { .. }
            ),
            "{role}: {error:?}"
        );
    }
    let frozen = "abs seen = ref node; erg at = place(arena: ins arena, value: dat node); \
                  println(int: at.n + seen.n);";
    let error = analyze_placement(frozen).expect_err(frozen);
    assert!(matches!(error, SemanticErrorKind::MoveFrozen { .. }), "{error:?}");
}

/// The value of a placement is an `Int` when it is an integer literal without a suffix.
///
/// BUG-0280, REQ-OWN-0092, REQ-TYPE-0029
#[test]
fn a_placed_literal_fits_its_type() {
    let placed = |value: &str| {
        analyze_placement(&format!("erg at = place(arena: ins arena, value: {value}); drop(at);"))
    };
    placed("2147483647").expect("the largest `Int` is placed");
    let error = placed("2147483648").expect_err("no `Int` holds the literal");
    assert!(matches!(error, SemanticErrorKind::NumericLiteralOutOfRange { .. }), "{error:?}");
}
