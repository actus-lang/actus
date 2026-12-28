//! A struct that holds an arena owns it as a struct that holds a `Buffer` owns
//! the buffer (ADR-0130): values placed through it carry its provenance, it
//! cannot be given up while a view is live, and it cannot hold a view of a
//! value of its own arena.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{ArenaHolderError, SemanticErrorKind, analyze};

const PRELUDE: &str = "struct Node { value: Int, } struct Hv { erg a: Arena[128], } \
struct Link { erg h: Hv, } struct Wrap { erg inner: Hv, extra: Int, } \
struct Hv2 { erg a: Arena[128], erg n: Node, } \
verb take(dat h: Hv) {} verb lend(ins h: Hv) {} ";

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

fn analyze_main(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!("{PRELUDE}verb main() -> Int {{ {body} return 0; }}"))
}

const FRESH: &str = "erg h = Hv { a: Arena[128](), }; ";
const PLACED: &str =
    "erg h = Hv { a: Arena[128](), }; erg n = place(arena: ins h.a, value: Node { value: 1, }); ";
const VIEWED: &str = "erg h = Hv { a: Arena[128](), }; erg n = place(arena: ins h.a, value: Node { value: 1, }); abs v = ref n; ";

/// REQ-OWN-0042, REQ-OWN-0043
#[test]
fn places_through_a_holder_built_from_a_fresh_arena() {
    analyze_main(&format!("{PLACED}return n.value;")).expect("a holder owns its arena");
}

/// REQ-OWN-0042, REQ-OWN-0045
#[test]
fn drops_a_holder_built_from_a_moved_arena() {
    analyze_main("erg arena: Arena[128] = Arena[128](); erg h = Hv { a: arena, }; drop(h);")
        .expect("the holder owns the arena it took, so giving it up is not a use after release");
}

/// REQ-OWN-0045
#[test]
fn reads_a_value_placed_before_the_arena_moved_into_a_holder() {
    analyze_main(
        "erg arena: Arena[128] = Arena[128](); erg first = place(arena: ins arena, value: Node { value: 1, }); erg h = Hv { a: arena, }; return first.value;",
    )
    .expect("the provenance of the placed value moved to the holder, which is live");
}

/// REQ-OWN-0043
#[test]
fn places_through_a_field_path_of_a_nested_holder() {
    analyze_main(
        "erg l = Wrap { inner: Hv { a: Arena[128](), }, extra: 1, }; erg n = place(arena: ins l.inner.a, value: Node { value: 1, }); return n.value;",
    )
    .expect("a holder inside a holder places through its field path");
}

/// REQ-OWN-0043
#[test]
fn keeps_the_values_of_two_holders_apart() {
    analyze_main(&format!(
        "{PLACED}erg g = Hv {{ a: Arena[128](), }}; erg m = place(arena: ins g.a, value: Node {{ value: 2, }}); return n.value + m.value;"
    ))
    .expect("each holder has its own provenance");
}

/// REQ-OWN-0046
#[test]
fn moves_the_provenance_with_the_holder() {
    for (label, give) in [
        ("erg binding", "erg o = h;"),
        ("struct field", "erg o = Link { h: h, };"),
        (
            "payload",
            "erg o = Option[Hv].Some(h); erg seen = case abs o { Option.Some(_) => 1, Option.None => 0, };",
        ),
    ] {
        analyze_main(&format!("{PLACED}{give} return n.value;"))
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// REQ-OWN-0046
#[test]
fn places_through_the_new_owner_of_a_holder() {
    analyze_main(&format!(
        "{FRESH}erg o = h; erg n = place(arena: ins o.a, value: Node {{ value: 3, }}); return n.value;"
    ))
    .expect("values placed through the new owner belong to it");
}

/// REQ-OWN-0046
#[test]
fn rejects_the_old_name_of_a_holder_that_moved() {
    let error = analyze_main(&format!(
        "{FRESH}erg o = h; erg n = place(arena: ins h.a, value: Node {{ value: 3, }}); return n.value;"
    ))
    .expect_err("the old name no longer holds the arena");
    assert!(matches!(error, SemanticErrorKind::UseAfterMove { name } if name == "h"));
}

/// REQ-OWN-0047
#[test]
fn rejects_a_value_read_after_its_holder_was_given_away() {
    for (label, give) in [("drop", "drop(h);"), ("dat argument", "take(h: dat h);")] {
        let error = analyze_main(&format!("{PLACED}{give} return n.value;")).expect_err(label);
        assert!(
            matches!(error, SemanticErrorKind::ArenaReferenceReleased { arena, reference }
                if arena == "h" && reference == "n"),
            "{label}"
        );
    }
}

/// REQ-VIEW-0041
#[test]
fn rejects_giving_up_a_holder_while_a_view_of_its_values_is_live() {
    for (label, give) in [
        ("drop", "drop(h);"),
        ("dat argument", "take(h: h);"),
        ("erg binding", "erg o = h;"),
        ("assignment", "h = Hv { a: Arena[128](), };"),
        ("move of the arena field", "erg x = h.a;"),
        ("assignment to the arena field", "h.a = Arena[128]();"),
    ] {
        let error = analyze_main(&format!("{VIEWED}{give} return v.value;")).expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::ArenaReferenceLive { arena, reference }
                if arena == "h" && reference == "v"),
            "{label}: {error:?}"
        );
    }
}

/// REQ-VIEW-0041
#[test]
fn rejects_moving_a_nested_holder_while_a_view_is_live() {
    let place = "erg l = Wrap { inner: Hv { a: Arena[128](), }, extra: 1, }; erg n = place(arena: ins l.inner.a, value: Node { value: 1, }); abs v = ref n; ";
    for (label, give) in [("drop", "drop(l);"), ("inner holder", "take(h: l.inner);")] {
        let error = analyze_main(&format!("{place}{give} return v.value;")).expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::ArenaReferenceLive { arena, .. } if arena == "l"),
            "{label}: {error:?}"
        );
    }
}

/// REQ-VIEW-0042
#[test]
fn rejects_moving_an_arena_into_a_holder_while_a_view_is_live() {
    let error = analyze_main(
        "erg arena: Arena[128] = Arena[128](); erg first = place(arena: ins arena, value: Node { value: 1, }); abs v = ref first; erg h = Hv { a: arena, }; return v.value;",
    )
    .expect_err("a live view blocks the move of its arena into a holder");
    assert!(matches!(error, SemanticErrorKind::ArenaReferenceLive { arena, reference }
        if arena == "arena" && reference == "v"));
}

/// REQ-VIEW-0041
#[test]
fn releases_a_holder_after_the_block_of_its_view_ended() {
    analyze_main(&format!(
        "{PLACED}erg seen: Int = 0; {{ abs v = ref n; seen = v.value; }} drop(h); return seen;"
    ))
    .expect("a view in a closed block does not block the release");
}

/// REQ-VIEW-0043
#[test]
fn lends_the_arena_of_an_ins_holder_for_placement() {
    analyze_source(&format!(
        "{PRELUDE}verb fill(ins h: Hv) -> Int {{ erg n = place(arena: ins h.a, value: Node {{ value: 1, }}); return n.value; }} verb main() -> Int {{ {FRESH} return fill(h: ins h); }}"
    ))
    .expect("an ins holder lends its arena");
}

/// REQ-VIEW-0043
#[test]
fn keeps_a_value_placed_in_an_ins_holder_inside_the_call() {
    for (label, source) in [
        (
            "return",
            "verb leak(ins h: Hv) -> Node { erg n = place(arena: ins h.a, value: Node { value: 1, }); return n; } verb main() {}",
        ),
        (
            "store into another ins parameter",
            "verb leak(ins h: Hv, ins t: Node) { erg n = place(arena: ins h.a, value: Node { value: 1, }); t = n; } verb main() {}",
        ),
    ] {
        let error = analyze_source(&format!("{PRELUDE}{source}")).expect_err(label);
        assert!(matches!(error, SemanticErrorKind::ArenaReferenceEscape { .. }), "{label}");
    }
}

/// REQ-VIEW-0044
#[test]
fn rejects_placing_through_an_abs_holder_as_a_mutation_through_a_view() {
    for (label, source) in [
        (
            "parameter",
            "verb f(abs h: Hv) -> Int { erg n = place(arena: ins h.a, value: Node { value: 1, }); return n.value; } verb main() {}",
        ),
        (
            "view binding",
            "verb main() -> Int { erg h = Hv { a: Arena[128](), }; abs g = ref h; erg n = place(arena: ins g.a, value: Node { value: 1, }); return n.value; }",
        ),
    ] {
        let error = analyze_source(&format!("{PRELUDE}{source}")).expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::InvalidArgumentRole { callee, parameter, .. }
                if callee == "place" && parameter == "arena"),
            "{label}: {error:?}"
        );
    }
}

/// REQ-TYPE-0011
#[test]
fn rejects_an_arena_field_that_is_not_erg() {
    for (label, field) in [("no role", "a: Arena[64],"), ("abs", "abs a: Arena[64],")] {
        let error =
            analyze_source(&format!("struct Bad {{ {field} }} verb main() {{}}")).expect_err(label);
        assert!(
            matches!(error, SemanticErrorKind::ArenaHolder(ArenaHolderError::FieldRole { struct_name, field })
                if struct_name == "Bad" && field == "a"),
            "{label}"
        );
    }
}

/// REQ-COPY-0026
#[test]
fn keeps_the_existing_errors_for_an_ins_arena_field_and_a_copy_struct() {
    let ins = analyze_source("struct Bad { ins a: Arena[64], } verb main() {}")
        .expect_err("an ins field is not allowed");
    assert!(matches!(ins, SemanticErrorKind::InvalidStructFieldRole { .. }));
    let copy = analyze_source("meta copy struct Bad { erg a: Arena[64], } verb main() {}")
        .expect_err("an arena cannot be copied");
    assert!(
        matches!(copy, SemanticErrorKind::InvalidCopyType { declaration, .. } if declaration == "Bad")
    );
}

const LOOK: &str = "struct Look1 { erg a: Arena[128], abs seen: Node, } ";

/// REQ-OWN-0048, REQ-DIAG-0006
#[test]
fn rejects_a_holder_field_that_views_a_value_of_the_holders_arena() {
    let one = "erg one = Arena[128](); erg n = place(arena: ins one, value: Node { value: 1, }); ";
    for body in [
        format!("{one}erg h = Look1 {{ seen: n, a: one, }};"),
        format!("{one}abs v = ref n; erg h = Look1 {{ seen: v, a: one, }};"),
        format!("{one}erg m = n; erg h = Look1 {{ seen: m, a: one, }};"),
    ] {
        let error =
            analyze_source(&format!("{PRELUDE}{LOOK}verb main() {{ {body} }}")).expect_err(&body);
        assert!(
            matches!(&error, SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference { holder, field }) if holder == "Look1" && field == "seen"),
            "{body}: {error:?}"
        );
    }
}

/// A placed value that a holder takes is copied into it, whatever the form of the value is, and a
/// literal that took the arena before leaves nothing to copy.
/// REQ-OWN-0048, REQ-OWN-0103, REQ-OWN-0124
#[test]
fn a_holder_takes_the_copy_of_a_placed_value() {
    let node = "place(arena: ins one, value: Node { value: 1, })";
    let one = format!("erg one = Arena[128](); erg n = {node};");
    let fresh = "erg h = Hv2 { a: Arena[128](), n: Node { value: 0, }, };";
    for body in [
        format!("{one} erg h = Hv2 {{ n: n, a: one, }};"),
        format!("erg one = Arena[128](); erg h = Hv2 {{ n: {node}, a: one, }};"),
        format!(
            "{one} erg h = Hv2 {{ n: if one_is(k: 1) {{ n }} else {{ Node {{ value: 2, }} }}, a: one, }};"
        ),
        format!("{one} erg h = Boxes {{ n: Option[Node].Some(n), a: one, }};"),
        format!("{one} erg h = Deep {{ inner: Inner {{ n: n, }}, a: one, }};"),
        format!("{one} erg h = Hv2 {{ n: n, a: Arena[128](), }};"),
        format!("{one} erg h = Hv2 {{ a: Arena[128](), n: n, }};"),
        format!("{fresh} erg n = place(arena: ins h.a, value: Node {{ value: 1, }}); h.n = n;"),
        format!("{fresh} h.n = place(arena: ins h.a, value: Node {{ value: 1, }});"),
        format!("{fresh} {one} h.n = n;"),
    ] {
        let source = format!("{PRELUDE}{COPIES}verb main() {{ {body} }}");
        analyze_source(&source).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
    let error = analyze_main(&format!("{one} erg h = Hv2 {{ a: one, n: n, }};"))
        .expect_err("the arena has left when the value is read");
    assert!(
        matches!(&error, SemanticErrorKind::ArenaReferenceReleased { arena, reference }
            if arena == "one" && reference == "n"),
        "{error:?}"
    );
}

const COPIES: &str = "struct Inner { erg n: Node, } \
struct Boxes { erg n: Option[Node], erg a: Arena[128], } \
struct Deep { erg inner: Inner, erg a: Arena[128], } \
verb one_is(erg k: Int) -> Bool { return k == 1; } ";

/// REQ-OWN-0048, REQ-OWN-0103
#[test]
fn an_ins_holder_takes_a_copy_and_no_view_of_its_own_value() {
    let placed = "erg n = place(arena: ins h.a, value: Node { value: 1, });";
    analyze_source(&format!(
        "{PRELUDE}verb f(ins h: Hv2) {{ {placed} h.n = n; }} verb main() {{}}"
    ))
    .expect("the caller finds a copy in the holder");
    let error = analyze_source(&format!(
        "{PRELUDE}{SEER}verb f(ins h: Seer) {{ {placed} h.seen = some(n: abs n); }} verb main() {{}}"
    ))
    .expect_err("an ins holder cannot keep a view of a value of its own arena either");
    assert!(matches!(
        error,
        SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference { .. })
    ));
}

/// REQ-OWN-0048
#[test]
fn accepts_a_holder_field_that_holds_a_plain_value() {
    analyze_main(
        "erg h = Hv2 { a: Arena[128](), n: Node { value: 0, }, }; h.n = Node { value: 2, };",
    )
    .expect("a value that is not placed in the arena may be stored");
}

const SEER: &str = "struct Seer { erg a: Arena[128], erg seen: Option[abs Node], } \
struct Rows { erg a: Arena[128], erg xs: Array[Option[abs Node], 2], } \
struct Count { erg a: Arena[128], erg n: Int, } struct Look { abs n: Node, } \
struct Direct { erg a: Arena[128], erg look: Look, } \
verb some(abs n: Node) -> Option[abs Node] { return Option[abs Node].Some(n); } \
verb id(dat n: Node) -> Node { return n; } ";

fn analyze_seer(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!(
        "{PRELUDE}{SEER}verb go(erg k: Int) -> Int {{ {body} return 0; }} verb main() {{}}"
    ))
}

const SEEN: &str = "erg h = Seer { a: Arena[128](), seen: Option[abs Node].None, }; \
     erg n = place(arena: ins h.a, value: Node { value: 1, }); ";
const ONE: &str =
    "erg one = Arena[128](); erg n = place(arena: ins one, value: Node { value: 1, }); ";

/// GitHub issue #315: a view inside another value reached into the arena of its holder.
/// REQ-OWN-0048
#[test]
fn a_holder_stores_no_value_that_observes_its_own_arena() {
    for body in [
        format!("{SEEN}h.seen = Option[abs Node].Some(n);"),
        format!("{SEEN}h.seen = some(n: abs n);"),
        format!("{SEEN}h.seen = if k == 1 {{ Option[abs Node].Some(n) }} else {{ Option[abs Node].None }};"),
        format!("{SEEN}if k == 1 {{ abs v = ref n; h.seen = Option[abs Node].Some(v); }}"),
        "erg xs = Array[Option[abs Node], 2](); erg h = Rows { a: Arena[128](), xs: xs, }; \
         erg n = place(arena: ins h.a, value: Node { value: 1, }); h.xs[0] = Option[abs Node].Some(n);"
            .to_owned(),
        format!("{ONE}erg h = Seer {{ seen: Option[abs Node].Some(n), a: one, }};"),
        format!("{ONE}erg h = Seer {{ seen: some(n: abs n), a: one, }};"),
        format!("{ONE}erg h = Direct {{ look: Look {{ n: n, }}, a: one, }};"),
        format!("{ONE}erg h = Seer {{ seen: if k == 1 {{ some(n: abs n) }} else {{ Option[abs Node].None }}, a: one, }};"),
    ] {
        let error = analyze_seer(&body).expect_err(&body);
        assert!(
            matches!(&error, SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference { .. })),
            "{body}: {error:?}"
        );
    }
}

/// REQ-OWN-0048
#[test]
fn a_holder_stores_what_does_not_reach_into_its_own_arena() {
    for body in [
        format!("{SEEN}h.seen = Option[abs Node].None;"),
        format!("{SEEN}erg o = Node {{ value: 2, }}; h.seen = Option[abs Node].Some(o);"),
        format!("{ONE}erg h = Seer {{ a: Arena[128](), seen: Option[abs Node].Some(n), }};"),
        format!("{ONE}erg h = Hv2 {{ n: id(n: dat n), a: one, }};"),
        format!("{ONE}erg h = Count {{ n: n.value, a: one, }};"),
        "erg one = Arena[128](); \
         erg h = Hv2 { n: place(arena: ins one, value: Node { value: 1, }), a: Arena[128](), };"
            .to_owned(),
        format!("{SEEN}erg other = h.a; h.seen = Option[abs Node].Some(n);"),
    ] {
        analyze_seer(&body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
}

/// GitHub issue #316: a conditional and an unknown name in a literal of a holder stopped the
/// compiler.
/// REQ-OWN-0124
#[test]
fn a_field_of_a_holder_literal_is_judged_after_its_analysis() {
    for body in [
        "erg h = Count { a: Arena[128](), n: if k == 1 { 2 } else { 3 }, };",
        "erg h = Count { n: case k { 1 => 2, _ => 3, }, a: Arena[128](), };",
        "erg h = Count { a: case k { 1 => Arena[128](), _ => Arena[128](), }, n: 4, };",
    ] {
        analyze_seer(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
    for body in
        ["erg h = Count { a: Arena[128](), n: nope, };", "erg h = Count { a: nope, n: 1, };"]
    {
        let error = analyze_seer(body).expect_err(body);
        assert!(
            matches!(&error, SemanticErrorKind::UndeclaredIdentifier { name } if name == "nope"),
            "{body}: {error:?}"
        );
    }
}
